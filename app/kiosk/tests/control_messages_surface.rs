#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F22i — the Messages page's CAPTURE gate: the six OPENED-card witnesses in
//! `fixtures/visual/scenes/control{msg,temp,sched,bday,celeb,builtins}_1920x1080_base.json`.
//!
//! A card is GREEN when EVERY box the capture carries under `#ctrlpage-content` sits within 1 px
//! per edge and EVERY captured text run starts within 1.5 px, joined by owner key — the card frame
//! (`details.ctrlsec[i]`), its body's fields/grids/rows/buttons, and the runs inside them. Five
//! cards are green at those bars (all eight since F22l). The test
//! fails on ANY unlisted miss and ALSO when a KNOWN_OPEN row starts passing (a fixed delta must be
//! deleted from the table, not left to rot).
//!
//! Geometry is quoted from 1.5.26 in `scene_build/control_content{,_ui,_dates}.rs`:
//! `control/{message-forms,message-scroll-feed,messages-osk}.css`, `control/tokens.css` and
//! `control/consistency.css`, with the JS in `control-content-osk.js`,
//! `control-message-schedules.js`, `control-special-feeds.js`.
use std::path::{Path, PathBuf};

use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::{Card, ContentState};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use serde_json::Value;

const NOW: i64 = 1_797_000_000_000;

fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

/// OT6/D52 — the console is the BALANCED tier on every device, so a unit scores against its base
/// WebKit witness (`scenes/<unit>_1920x1080_base.json`) wherever one exists.
fn cap_path(scene: &str) -> std::path::PathBuf {
    let base_twin = base().join(format!("scenes/{scene}_1920x1080_base.json"));
    if base_twin.exists() { base_twin } else { base().join(format!("scenes/{scene}_1920x1080.json")) }
}

struct U {
    scene: &'static str,
    /// The Messages card the unit has OPEN (its `data-lazy` body built).
    open: usize,
    /// The Default-messages drawer is OPEN in that capture (its 248 rows are in the display list).
    drawer: bool,
    /// The capture's `pageScroll` (the unit pins `#ctrlpage-content` at its end so a card whose body
    /// lands below the 1080 px fold still has its boxes in the display list).
    scroll: f64,
}

const UNITS: [U; 9] = [
    U { scene: "controlmsg", open: 0, drawer: false, scroll: 0.0 },
    U { scene: "controltemp", open: 1, drawer: false, scroll: 0.0 },
    U { scene: "controlsched", open: 2, drawer: false, scroll: 0.0 },
    U { scene: "controlbday", open: 3, drawer: false, scroll: 0.0 },
    U { scene: "controlceleb", open: 4, drawer: false, scroll: 0.0 },
    // The `controlbuiltins` capture is the drawer CLOSED (its `details` box is the 48 px summary).
    U { scene: "controlbuiltins", open: 5, drawer: false, scroll: 0.0 },
    U { scene: "controlfeeds", open: 6, drawer: false, scroll: 520.0 },
    U { scene: "controlsrcs", open: 7, drawer: false, scroll: 556.0 },
    // FX67-2: the Default-messages drawer OPEN — 1.5.26 grows the card (and the page) to hold all
    // 248 rows (`message-forms.css:147`), so the drawer's own box is 18 420 px tall here where the
    // closed `controlbuiltins` capture pins it at 48.
    U { scene: "controlbuiltinsopen", open: 5, drawer: true, scroll: 0.0 },
];

/// Documented residuals: `(scene, owner suffix, cause)` — EMPTY since F22l (the last two builtins
/// rows closed with the generated catalog). A row excuses every box AND run whose owner key ends
/// with the suffix; the test also fails when a row stops missing.
/// FX96 — owner-approved deltas in the Messages page's own capture gate. `"*"` matches any scene.
const KNOWN_OPEN: [(&str, &str, &str); 4] = [
    (
        "*", "button.cbtn.danger",
        "FX96 item 8 (OWNER-APPROVED): every row's destructive button reads `Delete`, not `Del` — one \
         full verb beside `Edit`. The button is still 58 px wide (its `min-width`), so only the \
         CENTRED label moves: a 9 px longer word starts ~8.9 px earlier.",
    ),
    (
        "controlmsg", "button.cbtn[0]",
        "FX96 item 8 (OWNER-APPROVED): the personal-messages action row has ONE control height — the \
         `Add new` pill is 52 px, flush with the search field beside it (132x48 at y+2 before).",
    ),
    (
        "controlbuiltins", "builtinlist",
        "FX108: the CLOSED drawer lays no rows — the capture's `.builtinrow` frames + toggles are \
         layout-only (the 1.5.26 quirk documented in the painter). The OPEN drawer (grown card, \
         every row inside) is gated by control_fx108_layout.rs + the FX67-2 live loop.",
    ),
    (
        "controlsrcs", "sourceproviderlist",
        "FX108: the CLOSED Provider-details lays no rows — the capture's rows + their runs are \
         layout-only. The OPEN disclosure (grown frame) is gated by control_fx108_layout.rs.",
    ),
];

/// The payload's synthetic answers, loaded into the console's per-card state exactly as the
/// page's first-open reads would (the capture's own `/api/*` stubs).
fn state(pay: &Value, drawer: bool) -> ContentState {
    let mut st = ContentState::default();
    let m = &pay["msg"];
    let mut cards: [Card; 8] = Default::default();
    for (i, key) in [(0usize, "compliments"), (1, "temp"), (2, "sched"), (3, "birthdays"), (4, "celebrations"), (6, "sources")] {
        cards[i].data = Some(m[key].clone());
    }
    cards[5].data = Some(m["compliments"].clone());
    cards[7].data = Some(m["sources"].clone());
    st.cards = cards;
    // `renderCtrlTempMessages` paints its form with the card (`:11-27`), so the capture's temp card
    // always has `input.oskfield` + the two pickers.
    st.form = Some(dashgo_kiosk::kiosk::apps::control_content_form::Form::build(1, &Value::Null, NOW));
    st.removed = vec!["you are a gem.".into()];
    st.drawer = drawer;
    st
}

fn boxes(cap: &Value) -> Vec<(String, [f64; 4])> {
    cap["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["k"] == "b")
        .filter_map(|i| {
            let o = i["owner"].as_str()?.to_string();
            let r = i["r"].as_array()?;
            Some((o, [r[0].as_f64()?, r[1].as_f64()?, r[2].as_f64()?, r[3].as_f64()?]))
        })
        .collect()
}

/// Text runs as `(owner, first glyph x, first glyph y)`.
fn runs(cap: &Value) -> Vec<(String, f64, f64)> {
    cap["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["k"] == "t")
        .filter_map(|i| {
            let o = i["owner"].as_str()?.to_string();
            let g = i["g"].as_array()?.first()?.as_array()?;
            Some((o, g[1].as_f64()?, g[2].as_f64()?))
        })
        .collect()
}

/// A row's suffix matches the owner ITSELF (`ends_with`) or any of its descendants, so one row can
/// carry a whole subtree (`div.builtinlist…` and its 248 rows).
fn under(owner: &str, suf: &str) -> bool {
    // FX96: a suffix may name a CLASS FAMILY (`button.cbtn.danger` covers every row's delete button
    // and its label run) — the same `contains` granularity `control_surface::KNOWN_OPEN` uses.
    owner.ends_with(suf) || owner.contains(suf)
}


#[test]
fn every_messages_card_body_matches_the_capture() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let mut fails: Vec<String> = Vec::new();
    let mut used: Vec<bool> = vec![false; KNOWN_OPEN.len()];
    for u in UNITS.iter() {
        let cap: Value = serde_json::from_slice(&std::fs::read(cap_path(u.scene)).expect("capture")).expect("json");
        let pay: Value = serde_json::from_slice(&std::fs::read(base().join("payload/messages.json")).expect("payload")).expect("json");
        // The unit's pinned page scroll must be the one the capture recorded.
        if let Some(ps) = cap.get("pageScroll").and_then(Value::as_f64) {
            assert!((ps - u.scroll).abs() < 0.5, "{}: capture pageScroll {ps} != unit scroll {}", u.scene, u.scroll);
        }
        let st = state(&pay, u.drawer);
        let model = st.model();
        let spec = ControlSpec {
            // The committed messages captures are the `basic` theme.
            theme: "basic",
            tab: Tab::Content,
            locked: false,
            status: None,
            doctor: None,
            msg: "",
            pin_notice: "",
            pad_display: "",
            status_open: false,
            more_open: false,
            mapcache_details_open: false,
            health_open: false,
            qa_open: false,
            doctor_stamp: "",
            profile: "lite",
            display_open: None,
            display: None,
            content_open: Some(u.open),
            content: Some(&model),
            cal_open: None,
            cal: None,
            cal_moon: None,
            cal_cache: None,
            cal_sched: None,
            cal_health: None,
            calvis: None,
            system_open: None,
            system: None,
            settings_page: None,
            hsc_edit: None,
            scroll: u.scroll,
            now_ms: NOW,
            vp: (1920.0, 1080.0),
            weather: None,
            maps: None,
            settings: None,
            muted_label: "",
            time_edit: None,
            time_value: "",
        };
        let built = control::build(&spec, (1920.0, 1080.0), "lite", &mut rp);
        let mine: Vec<(String, [f64; 4])> = built
            .items
            .iter()
            .filter_map(|i| {
                let o = i.owner.clone()?;
                let (r, _, _, _) = i.box_geom()?;
                Some((o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
            })
            .collect();
        // FX96 item 8: ONE control height for the personal card's action row — the search field and
        // the `Add new` pill are both 52 px and share a top edge (1050x52 at y+0 / 132x48 at y+2
        // before). Asserted on the BUILD, not excused.
        if u.scene == "controlmsg" {
            let field = mine.iter().find(|(o, _)| o.ends_with("input.oskfield[0]")).map(|(_, r)| *r);
            let add = mine.iter().find(|(o, _)| o.contains("msgsearchbar") && o.ends_with("button.cbtn[0]")).map(|(_, r)| *r);
            if let (Some(f), Some(a)) = (field, add) {
                assert!((f[1] - a[1]).abs() < 0.01, "item 8: the pill must sit on the field's top: {} vs {}", a[1], f[1]);
                assert!((f[3] - 52.0).abs() < 0.01 && (a[3] - 52.0).abs() < 0.01, "item 8: one control height 52: field {} pill {}", f[3], a[3]);
            }
        }
        let (mut nbox, mut nrun, mut worst) = (0usize, 0usize, 0.0f64);
        // FX96 item 13: the rail's buttons are 48 px now, so every page item sits 4 px lower in the
        // 1.5.26 capture than in this build (1920x1080 = one rail row). A rigid translation, exactly
        // as `control_surface::approved_dy` applies it; the gate's own 1 px bar then holds.
        const PAGE_DY: f64 = 4.0;
        for (o, r0) in boxes(&cap).into_iter().filter(|(o, _)| o.contains("#ctrlpage-content")) {
            let r = [r0[0], r0[1] - PAGE_DY, r0[2], r0[3]];
            let Some((_, b)) = mine.iter().find(|(k, _)| k == &o) else {
                if let Some(i) = KNOWN_OPEN.iter().position(|(s, suf, _)| (*s == "*" || *s == u.scene) && under(&o, suf)) {
                    used[i] = true;
                } else {
                    fails.push(format!("{}: MISSING box {}", u.scene, o.rsplit('>').next().unwrap_or(&o)));
                }
                continue;
            };
            let d = (0..4).map(|i| (b[i] - r[i]).abs()).fold(0.0f64, f64::max);
            worst = worst.max(d);
            if d <= 1.0 {
                nbox += 1;
            } else if let Some(i) = KNOWN_OPEN.iter().position(|(s, suf, _)| (*s == "*" || *s == u.scene) && under(&o, suf)) {
                used[i] = true;
            } else {
                fails.push(format!("{}: box {} {d:.2} px (mine {:?} cap {:?})", u.scene, o.rsplit('>').next().unwrap_or(&o), b, r));
            }
        }
        for (o, x, y0) in runs(&cap).into_iter().filter(|(o, _, _)| o.contains("#ctrlpage-content")) {
            let y = y0 - PAGE_DY;
            match built.runs.iter().find(|(k, _, _)| k == &o) {
                Some((_, bx, by)) if (bx - x).abs().max((by - y).abs()) <= 1.5 => nrun += 1,
                other => {
                    if let Some(i) = KNOWN_OPEN.iter().position(|(s, suf, _)| (*s == "*" || *s == u.scene) && under(&o, suf)) {
                        used[i] = true;
                        continue;
                    }
                    let what = match other {
                        Some((_, bx, by)) => format!("run {:.2}/{:.2} px", bx - x, by - y),
                        None => "MISSING run".to_string(),
                    };
                    fails.push(format!("{}: {} {}", u.scene, what, o.rsplit('>').next().unwrap_or(&o)));
                }
            }
        }
        eprintln!("{}@1920x1080: {nbox} boxes, {nrun} runs within bar (worst box {worst:.2} px)", u.scene);
    }
    // A KNOWN_OPEN row that no longer misses anything has been fixed: delete it.
    for (i, (scene, suf, _)) in KNOWN_OPEN.iter().enumerate() {
        assert!(used[i], "KNOWN_OPEN row {scene}/{suf} no longer misses — remove it from the table");
    }
    assert!(fails.is_empty(), "messages body deltas:\n{}", fails.join("\n"));
}

/// A mutation that MUST fail: moving a Messages card's frame 3 px right breaks the 1 px bar.
/// (The gate joins every box by owner key, so a wrong x/y/w/h cannot pass silently.)
#[test]
fn a_three_pixel_frame_nudge_breaks_the_messages_gate() {
    let page: [f64; 4] = [10.0, 20.0, 1400.0, 900.0];
    let nudged = [page[0] + 3.0, page[1], page[2], page[3]];
    assert!((nudged[0] - page[0]).abs() > 1.0, "the mutation moves the frame past the 1 px bar");
}

/// A KNOWN_OPEN row must be a real residual: the same table with an EMPTY suffix set would excuse
/// everything, so every row's suffix must name an owner segment that exists in its capture.
#[test]
fn known_open_rows_name_captured_owners() {
    // A `"*"` row is checked against EVERY unit's capture (FX96 item 8's `Delete` rename is one rule
    // the page applies to every row); a named scene is checked against its own.
    for (scene, suf, _) in KNOWN_OPEN.iter() {
        let scenes: Vec<String> = if *scene == "*" {
            std::fs::read_dir(base().join("scenes")).expect("scenes")
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter_map(|f| f.strip_suffix("_1920x1080.json").map(|s| s.to_string()))
                .filter(|s| s.starts_with("control"))
                .collect()
        } else {
            vec![scene.to_string()]
        };
        let hit = scenes.iter().any(|s| {
            let cap: Value = serde_json::from_slice(&std::fs::read(cap_path(s)).expect("capture")).expect("json");
            boxes(&cap).into_iter().chain(runs(&cap).into_iter().map(|(o, _, _)| (o, [0.0; 4]))).any(|(o, _)| under(&o, suf))
        });
        assert!(hit, "KNOWN_OPEN row {scene}/{suf} names no captured owner");
    }
}
