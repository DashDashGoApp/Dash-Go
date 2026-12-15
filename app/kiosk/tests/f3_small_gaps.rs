#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3 — the small dashboard gaps, 1:1 with 1.5.26:
//!
//! 1. `#sun > .suntimes > #sunrise/#sunset` (`weather-now.js:91-105`): data `data::sunfmt`,
//!    geometry `layout::chromepill`. Gate = the committed dash capture's own glyph boxes
//!    (they carry the boot `–` runs, so the LANE is measured even though the payload had no sun
//!    times) + a synthetic-daily variant for the formatted times (boxes <= 1 px, text <= 1.5 px).
//! 2. The stale-calendar `#stale` "Check soon" pill (`data-refresh.js:66-74`,
//!    `display-health.js:75-76,102`): rule units + a painted-pill build from a synthetic
//!    `events.cache.json` with two stale calendar sources.
//! 3. `.ev.birthday` (`calendar.css:107`): a chip built from a synthetic birthday event must
//!    carry the class background and the event's own `border-left` colour.
use std::path::PathBuf;

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashBuild, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }
fn fonts() -> Option<String> { std::env::var("DASHGO_KIOSK_FONTS").ok() }

/// Build the dashboard exactly like `tests/scene_dashboard.rs` does: the capture's own app-shell
/// seam (`#calwrap` + the scroll port) is an INPUT, everything else is computed.
fn build(payload: &Value, vw: u32, vh: u32, profile: &str) -> DashBuild {
    let fdir = fonts().expect("DASHGO_KIOSK_FONTS");
    let z = Zone::load_named("America/Chicago");
    let scene_file = format!("scenes/dash_{vw}x{vh}.json");
    let table = StyleTable::load(&fix(&format!("styles_{vw}x{vh}.json"))).expect("style table");
    let fs = FeedScene::load(fix(&scene_file).to_str().unwrap());
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let data = data_from_payload(payload);
    let seam = DashScene::from_payload(payload);
    let clock = seam.clock(true);
    let mut rp = Replay::new(load_faces(&fdir));
    build_dashboard(&data, &seam, (vw as f64, vh as f64), profile, &clock, &z, &chrome, &table, &mut rp)
}

fn owns(scene: &Scene, needle: &str) -> Vec<std::sync::Arc<dashgo_kiosk::render::scene::Item>> {
    scene.items.iter().filter(|i| i.owner.as_deref().map(|o| o.contains(needle)).unwrap_or(false)).cloned().collect()
}

/// The capture's `#sunrise`/`#sunset` glyph rect (`g[0]` = the first glyph's `[ch, x, y, w, h]`).
fn cap_sun(cap: &Value, id: &str) -> [f64; 4] {
    for it in cap["items"].as_array().unwrap() {
        let o = it["owner"].as_str().unwrap_or("");
        if o.contains(&format!("span#{id}[")) && o.ends_with("~t0") {
            let g = it["g"].as_array().unwrap()[0].as_array().unwrap();
            return [g[1].as_f64().unwrap(), g[2].as_f64().unwrap(), g[3].as_f64().unwrap(), g[4].as_f64().unwrap()];
        }
    }
    panic!("capture has no #{id} run");
}

#[test]
fn sun_runs_land_where_the_capture_puts_them() {
    if fonts().is_none() { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return; }
    let payload = json(&fix("payload/dash.json"));
    for (vw, vh, profile) in [(1920u32, 1080u32, "lite"), (1024, 600, "balanced")] {
        let cap = json(&fix(&format!("scenes/dash_{vw}x{vh}.json")));
        let b = build(&payload, vw, vh, profile);
        let mut hits = 0;
        for (id, idx) in [("sunrise", 0), ("sunset", 1)] {
            let want = cap_sun(&cap, id);
            let items = owns(&b.scene, &format!("span#{id}[{idx}]"));
            assert_eq!(items.len(), 1, "{vw}x{vh}: one #{id} run");
            let g = items[0].glyphs().expect("#sunrise is text").to_vec();
            assert!(!g.is_empty(), "{vw}x{vh}: #{id} non-vacuity");
            let (x, y, w) = (g[0].1 as f64, g[0].2 as f64, g[0].3 as f64);
            // The capture's glyph y is the INLINE box top (line_top + half-leading); our glyph y is
            // the LINE-BOX top, so re-apply the half-leading before comparing.
            let lh = dashgo_kiosk::layout::chromepill::SUN_LINE_H;
            let gh = want[3];
            let painted_y = y + (lh - gh) / 2.0;
            assert!((x - want[0]).abs() <= 1.0, "{vw}x{vh} #{id} x {x} vs capture {}", want[0]);
            assert!((painted_y - want[1]).abs() <= 1.5, "{vw}x{vh} #{id} y {painted_y} vs capture {}", want[1]);
            assert!((w - want[2]).abs() <= 1.0, "{vw}x{vh} #{id} glyph advance {w} vs capture {}", want[2]);
            hits += 1;
        }
        assert_eq!(hits, 2, "{vw}x{vh}: both sun runs joined the capture");
    }
}

#[test]
fn sun_times_format_synthetic_daily_like_render_sun() {
    if fonts().is_none() { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return; }
    let mut payload = json(&fix("payload/dash.json"));
    payload["events"] = json!([]);
    payload["wx"]["daily"]["sunrise"] = json!(["2026-11-26T07:12"]);
    payload["wx"]["daily"]["sunset"] = json!(["2026-11-26T16:41"]);
    let b = build(&payload, 1920, 1080, "lite");
    let rise: String = owns(&b.scene, "span#sunrise[0]")[0].glyphs().unwrap().iter().map(|g| g.0).collect();
    let set: String = owns(&b.scene, "span#sunset[1]")[0].glyphs().unwrap().iter().map(|g| g.0).collect();
    assert_eq!(rise, "\u{2191} 07:12", "24 h sunrise = FMT.hm2 (2-digit hour)");
    assert_eq!(set, "\u{2193} 16:41", "24 h sunset");
    // 12 h (`clock24:false`) — `Intl.DateTimeFormat` hour12: `7:12 AM`, no leading zero.
    assert_eq!(dashgo_kiosk::data::sunfmt::hm2(7, 12, false), "7:12 AM");
    assert_eq!(dashgo_kiosk::data::sunfmt::hm2(0, 5, false), "12:05 AM");
    assert_eq!(dashgo_kiosk::data::sunfmt::hm2(16, 41, false), "4:41 PM");
    // No daily arrays but a weather payload: `renderSun`'s em-dash fallback, not the boot en dash.
    let mut bare = json(&fix("payload/dash.json"));
    bare["wx"]["daily"] = json!({});
    let b2 = build(&bare, 1920, 1080, "lite");
    let r2: String = owns(&b2.scene, "span#sunrise[0]")[0].glyphs().unwrap().iter().map(|g| g.0).collect();
    assert_eq!(r2, "\u{2191} \u{2014}");
}

#[test]
fn stale_rule_is_the_1_5_26_cal_issues_rule() {
    use dashgo_kiosk::data::calstale::*;
    let now = 1_766_000_000_000i64;
    let h = 3_600_000i64;
    let src = |name: &str, tag: &str, age_h: i64, exists: bool| CalSource { name: name.into(), tag: tag.into(), mtime_ms: Some(now - age_h * h), exists };
    assert_eq!(issues(&[src("Family", "", 10, true)], now, 48.0), Vec::<String>::new(), "fresh calendar is quiet");
    assert_eq!(issues(&[src("Family", "", 49, true)], now, 48.0), vec!["Family".to_string()], "> staleCalHours");
    assert_eq!(issues(&[src("Holidays", "holiday", 5000, true)], now, 48.0), Vec::<String>::new(), "holiday tag is exempt from the AGE test");
    assert_eq!(issues(&[src("Family", "", 49, true)], now, 0.0), Vec::<String>::new(), "staleCalHours 0 disables");
    assert_eq!(issues(&[src("Work", "", 1, false)], now, 48.0), vec!["Work".to_string()], "an unreadable feed is an issue");
    assert_eq!(entry_text(&[]), None);
    assert_eq!(entry_text(&["A".into()]).as_deref(), Some("A stale"));
    assert_eq!(entry_text(&["A".into(), "B".into()]).as_deref(), Some("2 cals stale"));
    assert_eq!(pill_text(&["A".into(), "B".into()]).as_deref(), Some("Check soon: 2 cals stale"));
    // The cache reader: `sources[]` -> issues.
    let cache = json!({"sources": [
        {"name": "Family", "tag": "", "mtimeMs": now - 60 * h, "exists": true},
        {"name": "Work", "tag": "", "mtimeMs": now - h, "exists": true}
    ]});
    assert_eq!(issues_from_cache(&cache, now, 48.0), vec!["Family".to_string()]);
    // FX3 — a LOADED cache (it has `events[]`) is 1.5.26's primary path: `CAL_ISSUES` is the cache's
    // own `issues[]` (event-cache.js:64-66 -> data-refresh.js:13), never the AGE test. the dev device's
    // chores/maintenance files are months old by design and must not raise the pill.
    let loaded = json!({"events": [], "issues": [], "sources": [
        {"name": "Chores", "tag": "", "mtimeMs": now - 3741 * h, "exists": true},
        {"name": "Maintenance", "tag": "", "mtimeMs": now - 3500 * h, "exists": true}
    ]});
    assert_eq!(issues_from_cache(&loaded, now, 48.0), Vec::<String>::new(), "loaded cache: old files are not stale");
    let unreadable = json!({"events": [], "issues": ["Work"], "sources": []});
    assert_eq!(issues_from_cache(&unreadable, now, 48.0), vec!["Work".to_string()], "loaded cache: its issues[] verbatim");
    assert_eq!(issues_from_cache(&json!({"events": []}), now, 48.0), Vec::<String>::new(), "no issues key = none");
}

#[test]
fn stale_pill_paints_right_aligned_when_calendars_are_old() {
    if fonts().is_none() { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return; }
    let payload = json(&fix("payload/dash.json"));
    let seam = DashScene::from_payload(&payload);
    let z = Zone::load_named("America/Chicago");
    let [y, m0, d, hh, mi, ss] = seam.pin;
    let now = z.utc_from_local(y, m0 + 1, d, hh, mi, ss);
    let stale = |name: &str, age_h: i64| json!({"name": name, "tag": "", "mtimeMs": now - age_h * 3_600_000, "exists": true});
    let cache = json!({"version": 11, "sources": [stale("Family", 60), stale("Work", 100)]});

    // Two stale calendars -> `"Check soon: 2 cals stale"`, right-aligned in the lane.
    let mut data = data_from_payload(&payload);
    data.events = EventsCache { raw: cache.clone(), ..Default::default() };
    let fdir = fonts().unwrap();
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("table");
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().unwrap());
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).unwrap();
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let clock = seam.clock(true);
    let b = build_dashboard(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome, &table, &mut Replay::new(load_faces(&fdir)));

    let lr: [f64; 4] = {
        let r = dashgo_kiosk::scene_build::box_items(&b.scene).into_iter().find(|(o, _)| o.contains("section.has-app-launcher#compliment[1]")).expect("lane rect").1;
        [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]
    };
    // The pill is a BOX since F27: `#stale.show`'s later `control-theme-actions-lite.css:51` rule
    // (`border:1px solid rgba(255,213,138,.35); border-radius:12px; background:rgba(255,213,138,.08);
    // padding:5px 10px; min-width/min-height:44px; color:#ffd58a`) wins over the bare
    // `display:inline-flex` rule, so the painted surface is a 44 px-tall amber chip.
    let pill_key = "button.show#stale[2]";
    let item = b.scene.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(pill_key))).expect("the pill box paints");
    let (bg, bc) = item.box_paint().expect("the pill's owner key is a border box");
    assert!(bg[3] > 0.0, "the pill carries the 8% amber fill, not a transparent run");
    assert!(bc[0][3] > 0.0 || bc[0][0] > 0.0, "and the 1 px amber border");
    let br: [f64; 4] = {
        let r = dashgo_kiosk::scene_build::box_items(&b.scene).into_iter().find(|(o, _)| o.ends_with(pill_key)).expect("pill rect").1;
        [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]
    };
    let lane_right = lr[0] + lr[2] - 36.0;
    assert!((br[0] + br[2] - lane_right).abs() <= 1.0, "pill box right {} vs lane content right {lane_right}", br[0] + br[2]);
    assert!((br[3] - 44.0).abs() <= 1.0, "min-height:44px drove the box height ({})", br[3]);
    assert!(br[2] >= 44.0, "min-width:44px");

    // The text runs sit INSIDE that box: right-aligned to the content edge (10 px padding + 1 px
    // border) and centred in the 44 px box.
    let runs: Vec<_> = b.scene.items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains(&format!("{pill_key}>span[0]")))).cloned().collect();
    assert_eq!(runs.len(), 1, "one wrapped line for 2 cals stale");
    let g = runs[0].glyphs().expect("the pill text is a run");
    let text: String = g.iter().map(|g| g.0).collect();
    assert_eq!(text, "Check soon: 2 cals stale");
    let right = g.last().unwrap().1 as f64 + g.last().unwrap().3 as f64;
    let text_right = br[0] + br[2] - 11.0;
    assert!((right - text_right).abs() <= 1.5, "pill text right {right} vs box content right {text_right}");
    assert!(g[0].2 as f64 > br[1] + 5.0 && (g[0].2 as f64) < br[1] + br[3] - 5.0, "text sits inside the padding box");

    // The compact tiers shrink the pill to 13 px (`responsive.css:187,194`): `densemin` is the fit
    // tier at 1024x600, and the 13 px chip is narrower + has 16 px line boxes.
    // `preflight-fit.js:3-12` thresholds: 1024x600 is `compact` (14 px), 960x600 is `dense`.
    assert_eq!(dashgo_kiosk::layout::tier::fit_tier(&json!(1024), &json!(600)), "compact");
    assert_eq!(dashgo_kiosk::layout::chromepill::pill_fs("compact"), 14.0);
    let tier = dashgo_kiosk::layout::tier::fit_tier(&json!(960), &json!(600));
    assert_eq!(tier, "dense", "960x600 tier");
    assert_eq!(dashgo_kiosk::layout::tier::fit_tier(&json!(800), &json!(480)), "min");
    assert_eq!(dashgo_kiosk::layout::chromepill::pill_fs(tier), 13.0);
    let lane = [lr[0], lr[1], lr[2], lr[3]];
    let (b14, _) = dashgo_kiosk::layout::chromepill::pill_layout(lane, 1920.0, "Check soon: 2 cals stale", 14.0);
    let (b13, r13) = dashgo_kiosk::layout::chromepill::pill_layout(lane, 1920.0, "Check soon: 2 cals stale", 13.0);
    assert!(b13[2] < b14[2], "13 px chip {} narrower than 14 px {}", b13[2], b14[2]);
    assert!((r13[0].1[3] - 16.0).abs() < 1e-9, "13 px line box is floor(13*1.25)=16");

    // Fresh calendars -> no pill (the negative half: the gate is not vacuously green).
    let fresh = json!({"version": 11, "sources": [json!({"name": "Family", "tag": "", "mtimeMs": now - 3_600_000, "exists": true})]});
    let mut data2 = data_from_payload(&payload);
    data2.events = EventsCache { raw: fresh, ..Default::default() };
    let b2 = build_dashboard(&data2, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome, &table, &mut Replay::new(load_faces(&fdir)));
    assert!(owns(&b2.scene, "button.show#stale[2]").is_empty(), "fresh calendars paint no pill");
}

#[test]
fn pay_span_bar_paints_the_pay_class_style() {
    if fonts().is_none() { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return; }
    // `classify(ev)`'s pay arm: `CONFIG.payMatch = /pay\s?day/i` (`calendar-span-helpers.js:13`),
    // ported in `layout::calendar::cal_sig::pay_match` and applied to the bar's class list in
    // `cal_plan.rs:72-77`. `.spanbar.pay{background:rgba(154,143,176,.2)}` (`calendar.css:131`).
    let span = |title: &str| json!({
        "d": 0, "h": 0, "mi": 0, "dur": 2880, "allDay": true, "title": title,
        "owner": "", "uid": "synthetic-span", "tag": "", "color": ""
    });
    let bg_of = |title: &str| {
        let mut payload = json(&fix("payload/dash.json"));
        payload["events"] = json!([span(title)]);
        let b = build(&payload, 1920, 1080, "lite");
        let bars: Vec<_> = owns(&b.scene, "spanbar").into_iter().filter(|i| i.box_paint().is_some()).collect();
        assert!(!bars.is_empty(), "the two-day all-day event paints a span bar");
        let pay = bars.iter().any(|i| i.owner.as_deref().unwrap_or("").contains(".pay"));
        let owners: Vec<String> = bars.iter().filter_map(|i| i.owner.clone()).collect();
        let (bg, _) = bars.last().unwrap().box_paint().unwrap();
        (pay, bg, owners)
    };
    let (pay, bg, owners) = bg_of("Pay day");
    assert!(pay, "the bar's class list carries `pay`: {owners:?}");
    assert!((bg[0] - 154.0).abs() < 1.0 && (bg[1] - 143.0).abs() < 1.0 && (bg[2] - 176.0).abs() < 1.0, "pay background rgb(154,143,176): {bg:?}");
    assert!((bg[3] - 0.2).abs() < 0.01, "pay background alpha .2: {bg:?}");
    // Mutation: a title the regex rejects keeps the stock bar fill, so the assertion above is real.
    let (pay2, bg2, _o2) = bg_of("Paycheque run");
    assert!(!pay2, "`paycheque` does not match the payday pattern");
    assert!((bg2[0] - 255.0).abs() < 1.0 && (bg2[3] - 0.09).abs() < 0.01, "stock bar fill rgba(255,255,255,.09): {bg2:?}");
}

#[test]
fn birthday_chip_carries_the_birthday_class_style() {
    if fonts().is_none() { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return; }
    // A synthetic birthday today, ALONE in the cell (`scenes_boot` event shape: `tag`/`color` are
    // top-level). A timed event lands as a `.ev` chip; an all-day one becomes a span bar, whose
    // paint is a separate (still unimplemented) surface — the class comes from the cal tag either way.
    let ev = |tag: &str, color: &str| json!({
        "d": 0, "h": 11, "mi": 30, "dur": 30, "allDay": false, "title": "Ada's Birthday",
        "owner": "", "uid": "synthetic-bday", "tag": tag, "color": color
    });
    let mut payload = json(&fix("payload/dash.json"));
    payload["events"] = json!([ev("birthday", "#d9c074")]);
    let b = build(&payload, 1920, 1080, "lite");
    assert!(b.missing_style.is_empty(), "no missing table rows: {:?}", b.missing_style);
    let chips: Vec<_> = owns(&b.scene, "div.ev.birthday[0]").into_iter().filter(|i| i.box_paint().is_some()).collect();
    assert_eq!(chips.len(), 1, "the birthday chip box paints");
    let (bg, bc) = chips[0].box_paint().expect("chip is a box");
    assert!((bg[0] - 217.0).abs() < 1.0 && (bg[1] - 192.0).abs() < 1.0 && (bg[2] - 116.0).abs() < 1.0, "class background rgb(217,192,116): {bg:?}");
    assert!((bg[3] - 0.14).abs() < 0.01, "class background alpha .14: {bg:?}");
    // `.ev.birthday{border-left-color:var(--today)}` is overridden by the inline per-event colour
    // (`calendar-grid-rows.js:108`) — the birthday calendar's own #d9c074.
    assert!((bc[3][0] - 217.0).abs() < 1.0 && (bc[3][1] - 192.0).abs() < 1.0 && (bc[3][2] - 116.0).abs() < 1.0, "border-left = cal colour: {:?}", bc[3]);
    // Non-vacuity of the comparison: the SAME chip without the birthday tag keeps the table's
    // plain `.ev` background, so the assertion above is not trivially true.
    let mut plain_payload = json(&fix("payload/dash.json"));
    plain_payload["events"] = json!([ev("", "#8fc4a6")]);
    let b2 = build(&plain_payload, 1920, 1080, "lite");
    let plain = owns(&b2.scene, "div.ev[0]").into_iter().filter(|i| i.box_paint().is_some()).next().expect("a plain chip paints");
    let (pbg, _) = plain.box_paint().unwrap();
    assert!((pbg[2] - bg[2]).abs() > 1.0 || (pbg[3] - bg[3]).abs() > 0.05, "plain vs birthday background must differ: {pbg:?}");
}
