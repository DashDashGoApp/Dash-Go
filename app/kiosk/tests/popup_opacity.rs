//! FX8f gate — every popup-family PANEL is OPAQUE, exactly like 1.5.26's
//! `#pop{background:linear-gradient(var(--panel),var(--panel)),var(--bg)}` and the same stack on
//! `#pophead` (`app/ui/css/dashboard/popups-alerts-maps.css:11-13`, `:26-29` @ v1.5.26).
//!
//! That declaration is opaque by construction: the `--panel` colour is composited over the page's
//! `--bg`, and the whole panel is painted on top of the scrim. The native port must do the same,
//! but the theme tables carry a RAW `--panel` — a ~2.5-4.5 % white wash (`rgba(255,255,255,0.045)`,
//! `visual/themes_gen.rs`) — so a builder that paints the token as-is paints a SEE-THROUGH panel:
//! the dashboard shows through the weather/alert/simplepop/confirm dialogs.
//!
//! The gate is a PIXEL gate, because the defect is only observable in the composed frame:
//!
//! 1. every family member is built TWICE over two different pages (a bright one and a dark one)
//!    with identical popup arguments, painted, and the panel's interior must be byte-identical
//!    in both frames. A see-through panel differs; an opaque one cannot.
//! 2. the panel ground's MODAL colour is the flattened stack — `--panel` composited over `--bg`
//!    with the JS's own `dtPanelBaseRGB` arithmetic (`event-popup.js:144-148` @ v1.5.26) — not the
//!    wash and not the page colour.
//!
//! Both legs run twice: the base tier (a dark `basic` theme table) and the paper theme (the
//! F25-6 light-theme block, `popup_light.rs`), whose `#scrim`/`#pop` literals are a different
//! branch of the same paint. The paper legs also witness that the LIGHT branch is live: the pixel
//! OUTSIDE the panel must be `rgba(18,28,34,0.48)` over the page (the paper `#scrim`, `:7-9`),
//! not the dark `rgba(0,0,0,.7)`.
use std::cell::RefCell;
use std::path::PathBuf;

use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::popup_weather::{build_popup_weather, Units, WeatherDayFacts, WeatherHour};
use dashgo_kiosk::scene_build::simplepop::{Block, Mode, Spec, TextCls};
use dashgo_kiosk::scene_build::wbform_confirm::build_confirm;
use dashgo_kiosk::scene_build::{build_popup_alert, build_popup_day, build_popup_event, build_popup_message, AlertFacts, DayText, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::pin_today;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VW: f64 = 1920.0;
const VH: f64 = 1080.0;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// A page: one opaque box filling the viewport, painted from the base scene. The popup builders
/// only read the body item (viewport + owner root + the `profile-lite` tier), so this is the whole
/// dashboard seam they need — and the page colour is what a SEE-THROUGH panel would let through.
fn page(profile: &str, bg: &str) -> Scene {
    // `profile-lite` sits on the `html` element itself, exactly as the captures key it; the popup
    // builders read the tier off the body owner (`frame_of`).
    let body = if profile == "lite" { "html.profile-lite[0]>body[0]".to_string() } else { "html[0]>body[0]".to_string() };
    let item = json!({
        "k": "b", "r": [0.0, 0.0, VW, VH], "owner": body, "pos": 0, "op": 1, "bg": bg,
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    });
    Scene::from_json(&json!({ "bodyBg": bg, "items": [item] }))
}

/// The two pages. Deliberately far apart in luminance AND hue, so a wash over the page cannot
/// coincidentally match the panel fill on both.
const BRIGHT: &str = "rgb(250, 246, 238)";
const DARK: &str = "rgb(8, 9, 12)";

/// The committed S2 table with a THEME's custom properties installed — the `ThemedStyles` seam the
/// popups read (`StyleTable::vars`). `basic` is the raw palette F25-5 gave the tables (the
/// translucent `--panel` this gate exists for); `paper` is 1.5.26's readability theme
/// (`themes_gen.rs`'s paper row, verbatim).
fn table(theme: &str) -> StyleTable {
    let mut t = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let vars: &[(&str, &str)] = match theme {
        "paper" => &[
            ("--accent", "#197a63"), ("--bg", "#f4efe4"), ("--dim", "#576166"),
            ("--dimmer", "#798287"), ("--endtime", "#5e6a70"), ("--fg", "#1f2527"),
            ("--line", "#b7c0c4"), ("--line-soft", "#d5dddf"),
            ("--panel", "rgba(20,28,34,0.045)"), ("--today", "#a66a12"),
        ],
        // The dark/basic palette's `--bg`/`--panel` pair (themes_gen.rs `amber`/`basic` shape).
        _ => &[
            ("--accent", "#7fd6a8"), ("--bg", "#0a0a0d"), ("--dim", "#8a8a93"),
            ("--dimmer", "#6c6c76"), ("--endtime", "#8f9bc5"), ("--fg", "#e8e8ea"),
            ("--line", "#43454f"), ("--line-soft", "#303239"),
            ("--panel", "rgba(255,255,255,0.045)"), ("--today", "#f0d35a"),
        ],
    };
    for (k, v) in vars {
        t.vars.insert((*k).to_string(), (*v).to_string());
    }
    t.theme = if theme == "paper" { "paper".to_string() } else { "basic".to_string() };
    t
}

/// `#rrggbb` / `rgb()` / `rgba()` → 8-bit channels + alpha (`varcolor`'s own accepted forms).
fn css(s: &str) -> [f64; 4] {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let n = u32::from_str_radix(h, 16).expect("hex colour");
        return [((n >> 16) & 255) as f64, ((n >> 8) & 255) as f64, (n & 255) as f64, 1.0];
    }
    let inner = s.trim_start_matches("rgba(").trim_start_matches("rgb(").trim_end_matches(')');
    let p: Vec<&str> = inner.split(',').map(str::trim).collect();
    let n = |i: usize, d: f64| p.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d);
    [n(0, 0.0), n(1, 0.0), n(2, 0.0), n(3, 1.0)]
}

/// `dtPanelBaseRGB` (`event-popup.js:144-148` @ v1.5.26): `--panel` composited over `--bg`,
/// rounded per channel — the JS the port's `popup_tint::flat_panel` transcribes.
fn flatten(bg: &str, panel: &str) -> [u8; 3] {
    let b = css(bg);
    let p = css(panel);
    std::array::from_fn(|i| (p[i] * p[3] + b[i] * (1.0 - p[3])).round() as u8)
}

/// The named + painted family member: its display list and its `#pop` border box.
struct Built { name: &'static str, items: Vec<std::sync::Arc<dashgo_kiosk::render::Item>>, panel: [f64; 4] }

fn day_model() -> (dashgo_kiosk::layout::day_timeline::DayModel, Value, i64) {
    let pay = json!({ "pin": [2026, 10, 19, 12, 0, 0], "day": { "d": 0, "events": [
        { "startMs": 1795100400000i64, "endMs": 1795105800000i64, "title": "Studio Session", "color": "#e0524f" },
        { "startMs": 1795107600000i64, "endMs": 1795113000000i64, "title": "Workshop Repair", "color": "#4f6ad8" },
        { "startMs": 1795118400000i64, "endMs": 1795122000000i64, "title": "Household Errand" },
        { "startMs": 1795068000000i64, "allDay": true, "title": "Bin Day", "color": "#d9c074" },
    ]}});
    let z = Zone::load_named("America/Chicago");
    let today = pin_today(&z, pay["pin"].as_array().unwrap());
    let day = pay["day"].clone();
    let day_ms = z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().unwrap().iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false)))
        .collect();
    (build_day_model(&z, day_ms, &evs, VW, VH), day, day_ms)
}

fn weather_facts() -> WeatherDayFacts {
    WeatherDayFacts {
        day_label: "Saturday, November 28".into(),
        condition: "Slight rain".into(),
        code: 61,
        high: Some(44.6), low: Some(31.2), feels: Some(38.0),
        precip_chance: Some(60.0), precip_total_mm: Some(3.0), wind_max: Some(12.4), uv: Some(4.0),
        sunrise: "06:52".into(), sunset: "16:31".into(),
        hours: (0..24).map(|h| WeatherHour {
            time: format!("{h:02}"), code: 61, temp: Some(40.0 + (h % 9) as f64), precip_chance: Some(35.0),
        }).collect(),
        notes: vec!["Synthetic note for the opacity gate.".into()],
        sources: Vec::new(),
        icon_style: dashgo_kiosk::scene_build::icons::Style::Soft,
        units: Units::default(),
    }
}

/// Every member of the family, built over `base` with `t`. `None` for a member whose build the
/// table cannot express would be a silent gap, so every arm always returns something and the
/// caller asserts the name count.
fn family(theme: &str, base: &Scene, rp: &mut Replay) -> Vec<Built> {
    let t = &table(theme);
    let z = Zone::load_named("America/Chicago");
    let mut out = Vec::new();

    // (1) the DAY popup, BOTH views (`#pop.daytimelinepop`, `day-timeline-popup.css:1-15`).
    let (model, day, day_ms) = day_model();
    let dt = DayText::of(&day, day_ms, &z);
    let pop = build_popup_day(&model, &dt, t, base, rp);
    for v in &pop.views {
        out.push(Built { name: if v.view == dashgo_kiosk::scene_build::DayView::List { "day popup (list)" } else { "day popup (timeline)" }, items: v.items.clone(), panel: v.panel });
    }

    // (2) the EVENT popup (`#pop.eventpop`).
    let facts = EventFacts {
        title: "Studio Session".into(),
        start_ms: 1795100400000, end_ms: Some(1795105800000), all_day: false,
        location: "Room 2".into(),
        description: "A synthetic description long enough to wrap onto a second line for the gate.".into(),
        calendar: "Studio".into(),
        writeback: true, writeback_recurring: false, writeback_pin: false, writeback_note: None,
        writeback_input: None,
    };
    let ev = build_popup_event(&facts, &z, t, base, rp);
    out.push(Built { name: "event popup", items: ev.items, panel: ev.panel });

    // (3) the WEATHER DAY popup (`#pop.weatherpop`), expanded (the `Show hourly` view).
    let w = build_popup_weather(&weather_facts(), t, base, rp);
    out.push(Built { name: "weather day popup", items: w.items, panel: w.panel });

    // (4) the WEATHER ALERT popup (the generic `#pop` shell, `alertpop::open`).
    let af = AlertFacts {
        event: "Flood Warning".into(), severity: "severe".into(), area: "Cook County".into(),
        headline: "Flooding expected".into(),
        desc: "Synthetic alert body for the opacity gate, long enough to wrap.".into(),
        instruction: "Move to higher ground.".into(), ends_ms: None,
    };
    let al = build_popup_alert(&af, 1795100400000, &z, t, base, rp);
    out.push(Built { name: "alert popup", items: al.items, panel: al.panel });

    // (5) the MESSAGE OPTIONS popup (`#pop.messagepop`).
    let msg = build_popup_message("Synthetic custom message", "custom", "Household", true, t, base, rp);
    out.push(Built { name: "message options", items: msg.items, panel: msg.panel });

    // (6) ONE shared small modal (`kiosk::simplepop` — health warnings/managed schedule).
    let spec = Spec {
        mode: Mode::Managed,
        title: "Managed schedule".into(),
        when: "Tuesday, July 14 · 09:00".into(),
        blocks: vec![Block::Text(TextCls::Intro, "Synthetic body for the opacity gate.".into())],
    };
    let sp = dashgo_kiosk::scene_build::simplepop::build(&spec, t, base, rp);
    out.push(Built { name: "simplepop", items: sp.items, panel: sp.panel });

    // (7) the WRITEBACK CONFIRM panel (`#pop.calendarconfirm`), with its error note.
    let cf = build_confirm("Delete this event?", "This cannot be undone.", "Delete permanently",
        Some("The calendar rejected the write."), t, base, rp);
    out.push(Built { name: "writeback confirm", items: cf.items, panel: cf.panel });
    out
}

/// The composed frame of one member over one page, plus the scene it came from (the occluder
/// source for the ground probe).
fn paint(items: &[std::sync::Arc<dashgo_kiosk::render::Item>], base: &Scene, rp: &RefCell<Replay>) -> (Pixmap, Scene) {
    let sc = base.with_items(items.to_vec());
    let mut r = rp.borrow_mut();
    r.paint(&sc);
    (r.pm.clone(), sc)
}

/// `[px, py, pw, ph]` of the panel, inset far enough that the 14 px corner radius cannot reach in
/// on the sides and the head shadow band (18/1.5+4 = 31 px) is only a small tail of the samples.
fn inside(panel: [f64; 4]) -> (i32, i32, i32, i32) {
    let x0 = (panel[0] as i32 + 2).max(0);
    let x1 = (panel[0] as i32 + panel[2] as i32 - 2).min(VW as i32);
    let y0 = (panel[1] as i32 + 16).max(0);
    let y1 = (panel[1] as i32 + panel[3] as i32 - 16).min(VH as i32);
    (x0, y0, x1, y1)
}

fn px(pm: &Pixmap, x: i32, y: i32) -> [u8; 4] {
    let i = ((y as usize) * pm.width() as usize + x as usize) * 4;
    let d = pm.data();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

/// The panel GROUND is painted by exactly three items of the family: the `#scrim`, the `#pop`
/// panel and the sticky `#pophead` (all three carry the same stack). Every other painted box, SVG
/// or run is CONTENT on top of it, and content must not be mistaken for the ground when the panel
/// is sampled.
fn is_ground(owner: &str) -> bool {
    let leaf = owner.rsplit('>').next().unwrap_or(owner);
    leaf.contains("#pop[") || leaf.contains("#scrim[") || leaf.contains("#pophead[")
}

/// Every content rect inside the composed popup — the boxes that are not the ground family, plus
/// every SVG and every text run box.
fn occluders(sc: &Scene) -> Vec<[f32; 4]> {
    let mut v: Vec<[f32; 4]> = dashgo_kiosk::scene_build::box_items(sc).into_iter()
        .filter(|(o, _)| !is_ground(o)).map(|(_, r)| r).collect();
    v.extend(dashgo_kiosk::scene_build::svg_items(sc).into_iter().map(|(_, r)| r));
    v.extend(dashgo_kiosk::scene_build::text_run_boxes(sc).into_iter().map(|(_, _, r)| r));
    v
}

/// The MODE of the panel's FREE ground pixels (interior minus every content rect): the colour the
/// CSS stack paints, robust to the head's 31 px shadow tail and to whatever cards sit on it.
fn ground(pm: &Pixmap, panel: [f64; 4], occ: &[[f32; 4]]) -> ([u8; 4], usize, usize) {
    let (x0, y0, x1, y1) = inside(panel);
    let mut counts: std::collections::HashMap<[u8; 4], usize> = std::collections::HashMap::new();
    let mut total = 0;
    for y in (y0..y1).step_by(2) {
        for x in (x0..x1).step_by(2) {
            if occ.iter().any(|r| (x as f32) >= r[0] && (x as f32) < r[0] + r[2] && (y as f32) >= r[1] && (y as f32) < r[1] + r[3]) { continue; }
            *counts.entry(px(pm, x, y)).or_default() += 1;
            total += 1;
        }
    }
    let (c, n) = counts.into_iter().max_by_key(|(_, n)| *n).expect("non-empty panel ground");
    (c, n, total)
}

fn run_leg(theme: &str, rp: &RefCell<Replay>) {
    let bright = page("lite", BRIGHT);
    let dark = page("lite", DARK);
    let mut r = rp.borrow_mut();
    let mut on_bright = family(theme, &bright, &mut r);
    let on_dark = family(theme, &dark, &mut r);
    drop(r);

    assert_eq!(on_bright.len(), 8, "{theme}: the whole family is built (8 surfaces)");
    assert_eq!(on_bright.len(), on_dark.len());

    let tb = table(theme);
    let want = flatten(tb.vars["--bg"].as_str(), tb.vars["--panel"].as_str());

    // Every miss is COLLECTED: the RED state of this gate is "which members are see-through",
    // so one failing member must not hide the rest.
    let mut fails: Vec<String> = Vec::new();
    for (i, b) in on_bright.iter_mut().enumerate() {
        let other = &on_dark[i];
        assert_eq!(b.name, other.name);
        let (pb, scb) = paint(&b.items, &bright, rp);
        let (pd, _) = paint(&other.items, &dark, rp);

        // (1) OPAQUE: the same popup over two different pages paints the same interior pixels.
        let (x0, y0, x1, y1) = inside(b.panel);
        let (mut diff, mut first) = (0, None);
        for y in y0..y1 {
            for x in x0..x1 {
                if px(&pb, x, y) != px(&pd, x, y) {
                    diff += 1;
                    first.get_or_insert((x, y, px(&pb, x, y), px(&pd, x, y)));
                }
            }
        }
        if diff != 0 {
            fails.push(format!(
                "{theme}/{}: SEE-THROUGH — {diff} interior pixels differ between a bright and a \
                 dark page (first at {first:?}); 1.5.26 paints \
                 `background:linear-gradient(var(--panel),var(--panel)),var(--bg)` over the scrim \
                 (popups-alerts-maps.css:11-13,26-29)", b.name));
        }

        // (2) the ground IS the flattened stack, not the wash and not the page.
        let occ = occluders(&scb);
        let (g, n, total) = ground(&pb, b.panel, &occ);
        if [g[0], g[1], g[2]] != want {
            fails.push(format!(
                "{theme}/{}: the panel ground is rgb({},{},{}) but `--panel` over `--bg` is \
                 rgb({},{},{}) — a raw wash was painted", b.name, g[0], g[1], g[2], want[0], want[1], want[2]));
        }
        if n * 10 < total * 4 {
            fails.push(format!("{theme}/{}: the ground is only {n}/{total} FREE interior samples — the \
                panel's own fill does not cover it", b.name));
        }

        // (3) paper: the LIGHT-theme block is live — the scrim outside the panel is
        // `rgba(18,28,34,0.48)` over the page (`popups-alerts-maps.css:7-9`), not `rgba(0,0,0,.7)`.
        if theme == "paper" {
            let page_c = css(BRIGHT);
            let s = css("rgba(18,28,34,0.48)");
            let want_out: [u8; 3] = std::array::from_fn(|k| {
                let base = [page_c[0], page_c[1], page_c[2]][k];
                (s[k] * s[3] + base * (1.0 - s[3])).round() as u8
            });
            let (x, y) = (4, 540);
            let got = px(&pb, x, y);
            if got[0].abs_diff(want_out[0]) > 1 || got[1].abs_diff(want_out[1]) > 1 || got[2].abs_diff(want_out[2]) > 1 {
                fails.push(format!(
                    "paper/{}: the scrim at ({x},{y}) is {got:?}, not the light-theme \
                     rgba(18,28,34,0.48) over the page ({want_out:?})", b.name));
            }
        }
    }
    assert!(fails.is_empty(), "{theme}: {} popup-panel miss(es):\n{}", fails.len(), fails.join("\n"));
}

#[test]
fn every_popup_panel_is_opaque_on_the_base_tier() {
    let Some(rp) = replay() else { return };
    run_leg("basic", &rp);
}

#[test]
fn every_popup_panel_is_opaque_on_the_paper_theme() {
    let Some(rp) = replay() else { return };
    run_leg("paper", &rp);
}
