#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-3 — the Control console's PAGE BODIES follow the ACTIVE THEME, gated against real WebKit
//! captures of the same pages under two non-`basic` themes.
//!
//! WITNESS: `fixtures/visual/scenes/control{displays,cals,sysdiag,set,temp}{paper,thanksgiving}
//! _1920x1080_base.json` — the REAL 1.5.26 console (balanced profile, 1920x1080) with the unit's own card
//! OPENED, after `_setTheme` applied the theme the way `applyTheme` does
//! (`config-runtime.js:26-29`: one `:root{}` node + `html[data-theme]`). Each capture records its
//! `theme`, so the gate reads the theme FROM the witness. The Overview page's equivalent units are
//! F25-2's `control{paper,thanksgiving}` (`tests/control_theme_shell.rs`) — the shell gate.
//!
//! WHAT IS COMPARED: every box the capture paints under `#ctrlmain` that the build also paints —
//! the `.ctrlsec` frame, `.actiongroup`, `.doctorcard`, `.stat` tiles, `.cbtn`/`.actionbtn`,
//! `summary:after` — by OWNER KEY, `bg` + border colour, within ONE 8-bit step; plus every page
//! TEXT run's colour (the `--dimmer` keys, the `--dim`/`--dim` body copy, the accent glyphs).
//!
//! 1.5.26 source, in bundle order (`app/ui/css/bundle.manifest.json`): `control/tokens.css:22-46`,
//! `control/lite-performance.css:42-50` (`body.ctrl-lite …{background:var(--ctrl-fill-quiet)}`),
//! `control/theme-weather.css:24-51` (`--ctrl-fill` for `.ctrlsec`, `--accent` for the caret) and
//! `control/layout.css:179,209,245` (`.actiongroup`/`.ctrlstatus-more` = `--ctrl-fill-quiet`, which
//! out-specify theme-weather there). `theme-weather.css:77-85` is the light-theme block `paper`
//! proves.
//!
//! MUTATION the gate catches: restore the `FILL`/`FILL_QUIET` literals in
//! `scene_build/control_overview.rs::section` and every `paper` unit fails at once.
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::{Card, ContentState};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::aa_dimmer;
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::control_display::DisplayModel;
use dashgo_kiosk::visual::palette::Palette;
use dashgo_kiosk::visual::varcolor::{ctrl_tokens, parse};
use serde_json::Value;

fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

fn payload(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(base().join(format!("payload/{name}.json"))).expect("payload")).expect("json")
}

/// OT6/D52 — the console is the BALANCED tier on every device, so each themed page is compared
/// against its base WebKit witness (`scenes/<scene>_1920x1080_base.json`). The Settings units'
/// twins were captured with the retired Performance-profile card hidden
/// (`DASHGO_SCENE_CSS='details.ctrlsec-profile{display:none!important}'`).
fn cap(scene: &str) -> Value {
    let p = base().join(format!("scenes/{scene}_1920x1080_base.json"));
    let buf = std::fs::read(&p).unwrap_or_else(|e| panic!("capture {}: {e}", p.display()));
    serde_json::from_slice(&buf).expect("json")
}

/// `NOW` — the pinned wall clock every console capture was taken at.
const NOW: i64 = 1_797_000_000_000;

/// One page: its basic sibling's name, the card it has open, and the payload it renders.
struct Page {
    /// The capture's scene prefix (`<prefix>{paper,thanksgiving}_1920x1080.json`).
    prefix: &'static str,
    tab: Tab,
    payload: &'static str,
}

const PAGES: [Page; 5] = [
    Page { prefix: "controldisplays", tab: Tab::Display, payload: "controldisplays" },
    Page { prefix: "controlcals", tab: Tab::Calendars, payload: "controlcals" },
    Page { prefix: "controlsysdiag", tab: Tab::System, payload: "controlsysdiag" },
    Page { prefix: "controlset", tab: Tab::Settings, payload: "controlset" },
    Page { prefix: "controltemp", tab: Tab::Content, payload: "messages" },
];

/// The Messages card state (`control_messages_surface.rs`'s loader, trimmed to the Temp card).
fn content_state(pay: &Value) -> ContentState {
    let mut st = ContentState::default();
    let m = &pay["msg"];
    let mut cards: [Card; 8] = Default::default();
    for (i, key) in [(0usize, "compliments"), (1, "temp"), (2, "sched"), (3, "birthdays"), (4, "celebrations"), (6, "sources")] {
        cards[i].data = Some(m[key].clone());
    }
    st.cards = cards;
    st.form = Some(dashgo_kiosk::kiosk::apps::control_content_form::Form::build(1, &Value::Null, NOW));
    st.removed = vec!["you are a gem.".into()];
    st
}

fn empty_spec<'a>(theme: &'a str, tab: Tab) -> ControlSpec<'a> {
    ControlSpec {
        theme,
        tab,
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
        content_open: None,
        content: None,
        cal_open: None,
        cal: None,
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: None,
        system: None,
        scroll: 0.0,
        now_ms: NOW,
        vp: (1920.0, 1080.0),
        weather: None,
        maps: None,
        settings: None,
        muted_label: "",
        time_edit: None,
        time_value: "",
        settings_page: None,
        hsc_edit: None,
    }
}

/// Build `page` under `theme` and return `(owner -> (bg, bc), owner -> colour)`.
///
/// Every model is built BEFORE the spec because `ControlSpec` borrows them.
fn build(page: &Page, theme: &str, rp: &mut Replay) -> (Vec<(String, ([f32; 4], [[f32; 4]; 4]))>, Vec<(String, [f32; 4])>) {
    let pay = payload(page.payload);
    let themes: Vec<String> = pay["themes"]["themes"]
        .as_array()
        .map(|a| a.iter().filter_map(|e| e.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false }));
    let dm = DisplayModel {
        themes: &themes,
        current: pay["themes"]["current"].as_str().unwrap_or("basic"),
        base: pay["themes"]["base"].as_str().unwrap_or("basic"),
        seasonal: pay["themes"]["seasonal"].as_bool().unwrap_or(false),
        settings: &settings,
        // FX63-1: a capture renders a card WITH its body, so nothing is owed to the lane.
        owed: 0,
        // FX66-3: the capture is the picker's default (`calendar`) target.
        target: 0,
    };
    let mg = pay.pointer("/routes/~1api~1calendars~1manage").map(dashgo_kiosk::data::calendars_api::Manage::from_value);
    let doc = DoctorModel::from_value(&pay["doctor"]);
    let sv = dashgo_kiosk::scene_build::control_set::SettingsView {
        // OT6: the Settings page's first card is the Security/PIN card (the profile card retired).
        open: Some(0),
        security: pay.get("lock"),
        location: None,
        geo: None,
        people: None,
        rename: None,
        pin_form: None,
        todo: None,
        armed: None,
        confirm: None,
        loc_editing: false,
        osk: None,
        owed: 0,
    };
    let st = content_state(&pay);
    let model = st.model();
    let mut sp = empty_spec(theme, page.tab);
    match page.prefix {
        "controldisplays" => {
            sp.display_open = Some(5);
            sp.display = Some(&dm);
        }
        "controlcals" => {
            sp.cal_open = Some(0);
            sp.cal = mg.as_ref();
        }
        "controlsysdiag" => {
            sp.doctor = Some(&doc);
            sp.system_open = Some(4);
        }
        "controlsetsec" => sp.settings_page = Some(&sv),
        _ => {
            sp.content_open = Some(1);
            sp.content = Some(&model);
        }
    }
    let built = control::build(&sp, (1920.0, 1080.0), "lite", rp);
    let boxes = built.items.iter().filter_map(|i| Some((i.owner.clone()?, i.box_paint()?))).collect();
    let text = built.items.iter().filter_map(|i| Some((i.owner.clone()?, i.color()?))).collect();
    (boxes, text)
}

fn to8(q: [f32; 4]) -> [u8; 4] {
    let c = |v: f32| (v.clamp(0.0, 255.0)).round() as u8;
    let qa = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(q[0]), c(q[1]), c(q[2]), qa(q[3])]
}

fn near(a: [u8; 4], b: [u8; 4]) -> Option<u8> {
    let d = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
    (d <= 1).then_some(d)
}

fn in_body(o: &str) -> bool { o.contains("div#ctrlmain[4]") }

/// FX96 item 1 — the expected ink for a text run the capture painted in `--dimmer`.
///
/// The console no longer paints the palette's raw dimmer: `control_shell_tokens::shell_tokens`
/// lifts it with `aa_dimmer` to the first 8-bit triple that clears 4.65:1 on the CARD fill
/// (§6 row 1). The 1.5.26 capture still carries the RAW `palette.dimmer()`, so a run whose capture
/// colour IS that raw ink is compared against the lifted token; every other run (fg / dim / accent)
/// is compared with the capture byte for byte, as before.
///
/// This is a derivation, not a tolerance: the lift is re-computed from the same theme palette and
/// the same `aa_dimmer`, so a theme-blind build (one theme's dimmer painted for both) still fails.
fn expected_text(theme: &str, cap: [u8; 4]) -> [u8; 4] {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let p = Palette::from_theme(theme);
    let raw = p.dimmer();
    if cap != [ch(raw.r), ch(raw.g), ch(raw.b), ch(raw.a)] {
        return cap;
    }
    let d = aa_dimmer(raw, ctrl_tokens(&p).fill, p.bg());
    [ch(d.r), ch(d.g), ch(d.b), cap[3]]
}

#[test]
fn the_control_page_bodies_paint_the_active_theme() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let mut fails: Vec<String> = Vec::new();
    let mut totals: Vec<(String, usize, usize, usize)> = Vec::new();

    for page in &PAGES {
        let (mine, mine_text) = build(page, "paper", &mut rp);
        let (thx, thx_text) = build(page, "thanksgiving", &mut rp);
        let mut per_theme = Vec::new();
        for theme in ["paper", "thanksgiving"] {
            let scene = format!("{}{}", page.prefix, theme);
            let c = cap(&scene);
            assert_eq!(c.get("theme").and_then(Value::as_str), Some(theme), "{scene}: capture theme");
            assert_eq!(c["profile"].as_str(), Some("balanced"), "{scene}: the base witness");
            let (src, src_text) = if theme == "paper" { (&mine, &mine_text) } else { (&thx, &thx_text) };
            let (mut n, mut worst, mut n_text, mut missing) = (0usize, 0u8, 0usize, 0usize);
            for it in c["items"].as_array().expect("items") {
                let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
                if !in_body(owner) {
                    continue;
                }
                if it["k"] == "b" {
                    let Some(cbg) = it.get("bg").and_then(Value::as_str).and_then(parse) else { continue };
                    let Some(cbc) = it.get("bc").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).and_then(parse) else { continue };
                    // A box the build does not paint at all is a GEOMETRY question, gated against
                    // the basic captures by `control_surface`/`control_messages_surface`; here it is
                    // counted and reported, never a colour verdict.
                    let Some((_, (bbg, bbc))) = src.iter().find(|(o, _)| o == owner) else {
                        missing += 1;
                        continue;
                    };
                    match near(to8(*bbg), cbg.quantised()) {
                        Some(d) => worst = worst.max(d),
                        None => fails.push(format!("{scene}: {} bg built {:?} != capture {:?}", owner.rsplit('>').next().unwrap_or(owner), to8(*bbg), cbg.quantised())),
                    }
                    if it["bw"].as_array().and_then(|a| a.first()).and_then(Value::as_f64).unwrap_or(0.0) > 0.0 {
                        match near(to8(bbc[0]), cbc.quantised()) {
                            Some(d) => worst = worst.max(d),
                            None => fails.push(format!("{scene}: {} bc built {:?} != capture {:?}", owner.rsplit('>').next().unwrap_or(owner), to8(bbc[0]), cbc.quantised())),
                        }
                    }
                    n += 1;
                } else if it["k"] == "t" {
                    let Some(cc) = it.get("c").and_then(Value::as_str).and_then(parse) else { continue };
                    let Some((_, b)) = src_text.iter().find(|(o, _)| o == owner) else { continue };
                    let want = expected_text(theme, cc.quantised());
                    match near(to8(*b), want) {
                        Some(d) => worst = worst.max(d),
                        None => fails.push(format!("{scene}: {} text built {:?} != capture {:?} (item 1: a --dimmer run is the lifted token {want:?})", owner.rsplit('>').next().unwrap_or(owner), to8(*b), cc.quantised())),
                    }
                    n_text += 1;
                }
            }
            // Non-vacuity: a page body must contribute real frames and real text.
            assert!(n >= 8, "{scene}: only {n} page-body boxes compared — the witness lost its body");
            assert!(n_text >= 5, "{scene}: only {n_text} page-body runs compared");
            assert!(worst <= 1, "{scene}: worst channel delta {worst}");
            if missing > 0 {
                eprintln!("{scene}: {missing} capture boxes have no counterpart in the build (geometry gate)");
            }
            per_theme.push(n);
        }
        // The two themes must paint this page DIFFERENTLY, or the unit proves nothing.
        let mut differs = 0;
        for (o, (bgp, _)) in &mine {
            if let Some((_, (bgt, _))) = thx.iter().find(|(x, _)| x == o) {
                if to8(*bgp) != to8(*bgt) {
                    differs += 1;
                }
            }
        }
        assert!(differs >= 5, "{}: paper and thanksgiving paint the same boxes", page.prefix);
        totals.push((page.prefix.to_string(), per_theme[0], per_theme[1], differs));
    }
    assert!(fails.is_empty(), "Control page bodies are theme-blind:\n{}", fails.join("\n"));
    for (p, n1, n2, d) in &totals {
        eprintln!("{p}: paper {n1} boxes, thanksgiving {n2}, {d} boxes differ");
    }
}
