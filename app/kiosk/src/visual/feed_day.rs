//! V4 feed — the day-popup timeline (crop 5) on the day scenes.
//!
//! Rust input: `day_timeline::build_day_model` (payload events are absolute ms of the pinned
//! day) + `day_boxes::day_boxes` (the C3 LU box model; `#pophead` height ported from T2 face
//! metrics via `pop_head_height`, scroll anchor via `scroll_initial` — the same seams the C3
//! gate drives). Every emitted box that paints a rect item in the scene (viewbar, grid,
//! hours column, hour lines, event buttons) is compared to the scene directly. The port also
//! emits containers that paint nothing (.dt-wrap/.dt-lines/.dt-events/.dt-viewcontent) and
//! `.dt-hour` labels: no scene anchor, and the C3 fixtures' event sets differ from day.json,
//! so no fixture join exists — those stay at their WebKit positions (listed per surface).
use super::feed::*;
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::day_boxes::{body_client_height, day_boxes, pop_head_height};
use crate::layout::day_timeline::{build_day_model, scroll_initial};
use crate::render::Replay;
use crate::time::tz::Zone;
use serde_json::Value;

pub fn feed_day(scene: &Scene, payload: &Value, z: &Zone, rp: &std::cell::RefCell<Replay>) -> SurfaceFeed {
    let (w, h) = scene.viewport();
    let pin = payload["pin"].as_array().unwrap();
    let today = pin_today(z, pin);
    let day = &payload["day"];
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().unwrap().iter().map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false))).collect();
    let model = build_day_model(z, today, &evs, w, h);
    let t = model.timeline.as_ref().expect("day payload stages a timeline");
    let when = rp.borrow_mut().measure("X", MONO_VAR_STACK, 500, 19.0, 0.0);
    let head_px = pop_head_height(&FaceAt { adv: when.width, ascent: when.ascent, descent: when.descent, line_gap: when.line_gap });
    let viewbar_h = if w < 900.0 { 64.0 } else { 70.0 };
    let anchor = scroll_initial(Some(t), "timeline", body_client_height(w, h, head_px, &model, 0), viewbar_h + 12.0, None);
    let g = day_boxes(w, h, head_px, &model, anchor, 0);

    // Scene join: the popup subtree lives under body > #scrim.
    let body = scene.body();
    let scrim = scene.kid(&body, "div", &[], Some("scrim")).expect("#scrim in day scene");
    let pop = scene.kid(&scrim, "div", &["daytimelinepop"], Some("pop")).expect("#pop in day scene");
    let mut boxes = Vec::new();
    let sel_path = |sel: &str| -> Option<String> {
        let cls = sel.trim_start_matches('.');
        scene.find_desc(&pop, "div", &[cls], None)
    };
    for sel in [".dt-viewbar", ".dt-grid", ".dt-hours"] {
        let Some(b) = g.boxes.iter().find(|b| b.sel == sel) else { continue };
        let Some(p) = sel_path(sel) else { continue };
        if scene.rect_at(&p).is_none() {
            continue;
        }
        boxes.push(FeedBox { owner: p, class: sel.trim_start_matches('.'), old: None, new: b.rect_f64() });
    }
    // Lines + events: nth-of-type under their containers, DOM order == port idx order.
    let line_paths = match sel_path(".dt-lines") { Some(c) => scene.kids_by(&c, "div", &["dt-line"], None), None => vec![] };
    let mut nl = 0;
    while let Some(b) = g.boxes.iter().find(|b| b.sel == ".dt-line" && b.idx == nl) {
        if let Some(p) = line_paths.get(nl)
            && scene.rect_at(p).is_some() {
                boxes.push(FeedBox { owner: p.clone(), class: "dt-line", old: None, new: b.rect_f64() });
            }
        nl += 1;
    }
    let grid = match sel_path(".dt-grid") { Some(c) => c, None => pop.clone() };
    let ev_host = scene.find_desc(&grid, "div", &["dt-events"], None).expect(".dt-events host");
    let ev_paths = scene.kids_by(&ev_host, "button", &["dt-event"], None);
    let mut ne = 0;
    while let Some(b) = g.boxes.iter().find(|b| b.sel == ".dt-event" && b.idx == ne) {
        match ev_paths.get(ne) {
            Some(p) if scene.rect_at(p).is_some() => boxes.push(FeedBox { owner: p.clone(), class: "dt-event", old: None, new: b.rect_f64() }),
            _ => break,
        }
        ne += 1;
    }
    SurfaceFeed {
        surface: "day_popup",
        boxes,
        left_out: vec![
            ("#pop / #pophead / #poptop / #popbody", "popup chrome: panel box is derived by day_boxes (min(92vw,980) x min(88vh)) but the gate's CHECKED set starts at the viewbar; chrome stays at the WebKit position"),
            (".dt-wrap / .dt-lines / .dt-events / .dt-viewcontent", "paint nothing; C3 fixtures carry different event sets than day.json, so no fixture join exists"),
            (".dt-hour labels", "line-box text rows: painted only as text runs, and no matching-payload fixture join — left at WebKit position"),
            (".dt-viewtoggle / .dt-viewbtn / #popclose", "chrome buttons: glyph-width boxes, explicitly out of the C3 port's output"),
            (".dt-card-cal / .dt-card-dot", "event card internals: colored dot/cards, not boxed by day_boxes"),
        ],
    }
}
