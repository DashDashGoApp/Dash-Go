#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3a2b-1b (A) — audit: every scene item of the 13-row dashboard build whose paint style does
//! NOT come from an exact table hit, frozen as a baseline.
//!
//! Classification per built item owner, exactly the builder's own resolution order
//! (`scene_build::rowkeys::style_rep`): `exact` = `table.for_owner(owner)` hits; `remap` = the
//! week-row representative (`scene_build::rowkeys::representative`) covers it, which is itself an
//! exact table hit; `FALLBACK` = the class-signature fallback in `scene_build::keys::style` picks
//! an arbitrary variant (can be the wrong colour). The build mirrors `tests/daynum_rows.rs`
//! (13 week rows at 1920x1080 lite and 1024x600 balanced, basic table AND thanksgiving table).
//!
//! `#snapback` is special-cased: its paint comes from `scene_build::snapback`, not from its table
//! entry, so it is treated as RESOLVED only while its painted background equals the table's
//! today-pill (`div.daycell.today … span.d[0]`) background — the CSS contract (`--today`,
//! `calendar.css:141-149` + `:88`) that makes it follow the active theme. Otherwise it is a
//! FALLBACK entry.
//!
//! FROZEN BASELINE (any new fallback fails the test), per case — reasons:
//!   * `…#compliment[1]>div#comptext[1]>span[0]` / `>span[1]` (both viewports, both tables) —
//!     not in the capture: the capture's synthetic payload had no compliment text, so the
//!     `#comptext` div is captured but its child `span` lines were never rendered. The builder
//!     emits them under synthetic child owners (`msgtext.rs:207`) and paints them from the
//!     parent div's EXACT style (`msgtext::face_of` — themed `--fg`), so the paint is correct;
//!     they are frozen here because an owner-key audit cannot tell inheritance from a real
//!     signature-fallback guess.
//!   * `#snapback` was a themed fallback before Task B (hardcoded basic `--today`); it is now
//!     painted from the table's today-pill background and must NOT be in the list (asserted).
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, data_from_payload, svg_items, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use dashgo_kiosk::visual::themepaint;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn kiosk(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
}
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// `rgb(r, g, b)` / `rgba(r, g, b, a)` -> (r, g, b) rounded to the CSS byte.
fn rgb_of(s: &str) -> (u32, u32, u32) {
    let inner = s[s.find('(').unwrap() + 1..s.rfind(')').unwrap()].replace(' ', "");
    let mut it = inner.split(',');
    (it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap())
}

/// The table's today-day-number pill style (`span.d` inside the `div.daycell.today` cell):
/// its background is the active theme's `--today` (calendar.css:88). The capture pins exactly
/// one such element; a second one would make the pick ambiguous (asserted).
fn today_pill(t: &StyleTable) -> &dashgo_kiosk::visual::styles::PaintStyle {
    let mut hits: Vec<&String> = t.elements.keys()
        .filter(|k| k.contains("div.daycell.today") && k.ends_with(">span.d[0]"))
        .collect();
    hits.sort();
    assert_eq!(hits.len(), 1, "exactly one captured today pill expected, got {hits:?}");
    &t.elements[hits[0].as_str()]
}

/// Paint the scene and read one premultiplied pixel (the canvas is opaque where the button paints).
fn pixel(rp: &mut Replay, x: usize, y: usize) -> (u32, u32, u32) {
    let pw = rp.pm.width() as usize;
    let d = rp.pm.data();
    let i = (y * pw + x) * 4;
    (d[i] as u32, d[i + 1] as u32, d[i + 2] as u32)
}

struct Built {
    owners: Vec<String>, // every built item owner, in paint order (duplicates dropped by caller)
    snapback_box: Option<[f32; 4]>, // painted rect of the `#snapback` BOX item (None if absent)
    text: Vec<(String, (u32, u32, u32))>, // (owner, colour) of every text item
    boxes: Vec<String>,  // owners of box items
    svgs: Vec<String>,   // owners of svg items
}

/// Build the 13-row dashboard exactly like `daynum_rows.rs::build`, at one viewport/profile.
fn build(vp: (f64, f64), profile: &str, table: &StyleTable, rp: &mut Replay) -> Built {
    let z = Zone::load_named("America/Chicago");
    let payload = json(&fix("payload/dash.json"));
    let vw = vp.0 as u32;
    let vh = vp.1 as u32;
    let scene_file = format!("scenes/dash_{vw}x{vh}.json");
    let fs = FeedScene::load(fix(&scene_file).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let mut data = data_from_payload(&payload);
    // The owner's device setting: 2 weeks above + 10 below = 13 planned rows.
    data.settings.weeks_above = 2;
    data.settings.weeks_below = 10;
    assert_eq!(data.settings.calendar_weeks(), (2, 10), "13-row settings");
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let out = build_dashboard(&data, &seam, vp, profile, &clock, &z, &chrome, table, rp);
    let mut owners = Vec::new();
    for it in &out.scene.items {
        if let Some(o) = it.owner.as_deref() {
            owners.push(o.to_string());
        }
    }
    let sc = &out.scene;
    let boxes: Vec<String> = box_items(sc).into_iter().map(|(o, _)| o).collect();
    let svgs: Vec<String> = svg_items(sc).into_iter().map(|(o, _)| o).collect();
    let text: Vec<(String, (u32, u32, u32))> = sc.items.iter().filter_map(|it| {
        let o = it.owner.as_deref()?;
        let c = it.color()?;
        Some((o.to_string(), (c[0].round() as u32, c[1].round() as u32, c[2].round() as u32)))
    }).collect();
    let snapback_box = box_items(sc).into_iter().find(|(o, _)| o.contains("#snapback")).map(|(_, r)| r);
    rp.paint(sc);
    Built { owners, snapback_box, text, boxes, svgs }
}

/// Classify one owner by the builder's resolution order.
#[derive(PartialEq, Eq, Debug)]
enum Res { Exact, Remap, Fallback }

fn classify(t: &StyleTable, o: &str) -> Res {
    if t.for_owner(o).is_ok() {
        Res::Exact
    } else if dashgo_kiosk::scene_build::rowkeys::representative(t, o).is_some() {
        Res::Remap
    } else {
        Res::Fallback
    }
}

/// Per case: hard-coded frozen fallback set (exactly the audit output; any difference fails).
/// DOC lists each entry's reason. After Task B, `#snapback` must not appear here.
/// (case label, [(owner key + kind + painted colour, sorted)])
const FROZEN: &[(&str, &[&str])] = &[
    ("1920x1080 basic", &[
        "html.profile-lite[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[0] [text] painted=(232, 232, 234)",
        "html.profile-lite[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[1] [text] painted=(232, 232, 234)",
    ]),
    ("1920x1080 thanksgiving", &[
        "html.profile-lite[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[0] [text] painted=(244, 232, 216)",
        "html.profile-lite[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[1] [text] painted=(244, 232, 216)",
    ]),
    ("1024x600 basic", &[
        "html[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[0] [text] painted=(232, 232, 234)",
        "html[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[1] [text] painted=(232, 232, 234)",
    ]),
    ("1024x600 thanksgiving", &[
        "html[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[0] [text] painted=(244, 232, 216)",
        "html[0]>body[0]>div#app[4]>section.has-app-launcher#compliment[1]>div#comptext[1]>span[1] [text] painted=(244, 232, 216)",
    ]),
];

#[test]
fn fallback_audit() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&fonts));
    let mut snapback_pixels: Vec<((u32, u32, u32), (u32, u32, u32))> = Vec::new(); // (painted, table today pill)
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let styles = std::fs::read_to_string(kiosk(&format!("fixtures/visual/styles_{wh}.json"))).unwrap();
        let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{wh}.json"))).unwrap();
        let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette fixtures");
        let themed_text = themepaint::themed_text(&styles, &slots, "thanksgiving", &fx).unwrap_or_else(|p| panic!("{wh}: {p:?}"));
        let ttable = StyleTable::parse(&themed_text).expect("themed table");
        for (label, t) in [("basic", &table), ("thanksgiving", &ttable)] {
            let case = format!("{wh} {label}");
            let b = build((vw, vh), profile, t, &mut rp);
            let pill_bg = rgb_of(&today_pill(t).background_color);
            // The snapback "fixed" check: its painted background must equal the table today-pill.
            let painted = match b.snapback_box {
                Some(r) => pixel(&mut rp, (r[0] + 6.0).round() as usize, (r[1] + r[3] / 2.0).round() as usize),
                None => (0, 0, 0),
            };
            println!("{case}: snapback painted={painted:?} table today-pill bg={pill_bg:?}");
            snapback_pixels.push((painted, pill_bg));
            let box_owners: std::collections::BTreeSet<&str> = b.boxes.iter().map(String::as_str).collect();
            let svg_owners: std::collections::BTreeSet<&str> = b.svgs.iter().map(String::as_str).collect();
            let mut seen: std::collections::BTreeSet<String> = Default::default();
            let mut counts = (0usize, 0usize, 0usize);
            let mut fallbacks: Vec<String> = Vec::new();
            for o in &b.owners {
                if !seen.insert(o.clone()) {
                    continue;
                }
                match classify(t, o) {
                    Res::Exact => counts.0 += 1,
                    Res::Remap => counts.1 += 1,
                    Res::Fallback => counts.2 += 1,
                }
                // snapback: table-external paint — fixed only while painted bg == table today pill
                let snapback_fixed = o.contains("#snapback") && painted == pill_bg;
                let unfixed_snapback = o.contains("#snapback") && !snapback_fixed;
                if classify(t, o) == Res::Fallback || unfixed_snapback {
                    let kind = if box_owners.contains(o.as_str()) { "box" } else if svg_owners.contains(o.as_str()) { "svg" } else { "text" };
                    let colour = b.text.iter().find(|(to, _)| to == o).map(|(_, c)| format!("{c:?}")).unwrap_or_else(|| "n/a".into());
                    fallbacks.push(format!("{o} [{kind}] painted={colour}"));
                }
            }
            fallbacks.sort();
            fallbacks.dedup();
            println!("{case}: {} exact, {} remap, {} fallback owners", counts.0, counts.1, counts.2);
            for f in &fallbacks {
                println!("{case}: FALLBACK {f}");
            }
            // OT5-1 (D52): the frozen baseline was recorded against the lite document root; the
            // kiosk paints `html[0]` now, and the root token is not part of the fallback's identity.
            let frozen: Vec<&str> = FROZEN.iter().filter(|(c, _)| *c == case).flat_map(|(_, v)| v.iter().copied()).collect();
            let norm = |s: &str| s.replace("html.profile-lite[0]", "html[0]");
            let got: Vec<String> = fallbacks.iter().map(String::as_str).map(norm).collect();
            let frozen: Vec<String> = frozen.iter().map(|s| norm(s)).collect();
            assert_eq!(got, frozen, "{case}: fallback set differs from the frozen baseline");
            assert!(!frozen.iter().any(|o| o.contains("#snapback")), "{case}: #snapback must not be a frozen fallback");
        }
    }
    // per case: painted snapback bg must equal the table's today-pill bg; the two themes'
    // colours must actually differ (else the thanksgiving check is vacuous).
    let cases = ["1920x1080 basic", "1920x1080 thanksgiving", "1024x600 basic", "1024x600 thanksgiving"];
    for (case, (painted, pill)) in cases.iter().zip(&snapback_pixels) {
        assert_eq!(painted, pill, "{case}: painted snapback bg must equal the table today-pill bg");
    }
    assert_ne!(snapback_pixels[0].1, snapback_pixels[1].1, "basic and thanksgiving --today must differ (1920)");
    assert_ne!(snapback_pixels[2].1, snapback_pixels[3].1, "basic and thanksgiving --today must differ (1024)");
}
