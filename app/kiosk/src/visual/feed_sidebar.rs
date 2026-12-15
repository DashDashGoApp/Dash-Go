//! V4 feed — sidebar (crop 4: now-weather + 14-day strip) on the dash scenes.
//!
//! Rust input: `weather_now::render_weather` (C7b content tree over payload.wx/aqi) +
//! `sidebar_geom::sidebar_layout` (C7c boxes, agenda-flow seam from the C6b2 agenda model,
//! dock state = applied classes; the V3 scenes settle dock-free — the painted wxnow/wx14 prove
//! it and the structural comparison below fails loudly otherwise). Column boxes compare with
//! the scene's painted rects directly (page-absolute, the same space the C7c gate normalized
//! to); wx14 rows paint `.wxday` rect items (direct compare); wxnow pills + wx14 row kids
//! (`.dd/.temps/.hi/.lo/.desc/.ic`) paint nothing, so their explicit `old` WebKit rects come
//! from the C7c fixture join (`webkit_sidebar_geom_{W}x{H}.json`, the phase matching this
//! scene's profile+typography), trusted only after the row/wxnow rects themselves matched the
//! scene (content-equality proof, same rule as the agenda feed).
use super::feed::*;
use super::feed_agenda::near;
use crate::layout::calendar::agenda::render_agenda;
use crate::layout::calendar::agenda_geom::{AgendaFaces, AgendaSizes, GeomCtx, agenda_boxes, default_title_stack};
use crate::layout::calendar::cal_wx_geom::FaceAt as CalFaceAt;
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::calendar::cal_wrap_cache::WrapCache;
use crate::data::geomtype::DEFAULT_SIDEBAR_WIDTH_PX;
use crate::layout::sidebar_geom::{Classes, Rect as SbRect, SbFaces, sidebar_layout, sb_sizes};
use crate::layout::weather_now::render_weather;
use crate::render::Replay;
use crate::render::fontpresets::FontSettings;
use crate::time::tz::Zone;
use serde_json::{json, Value};

pub fn feed_sidebar(scene: &Scene, payload: &Value, z: &Zone, rp: &std::cell::RefCell<Replay>) -> SurfaceFeed {
    let (w, h) = scene.viewport();
    let sz = sb_sizes(w, h, DEFAULT_SIDEBAR_WIDTH_PX);
    let today = pin_today(z, payload["pin"].as_array().unwrap());

    // Agenda-flow seam (identical to the C7c gate's).
    let events = agenda_events(z, today, payload["events"].as_array().unwrap());
    let tree = render_agenda(z, true, today, &json!(3), &events);
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64 };
    let m18 = rp.borrow_mut().measure("X", MONO_VAR_STACK, 600, 18.0, 0.0);
    let ag_faces = AgendaFaces { mono18: CalFaceAt { adv: m18.width, ascent: m18.ascent, descent: m18.descent, line_gap: m18.line_gap } };
    let ctx = GeomCtx { sizes: AgendaSizes::new(&sz.fit, w, h, 380.0, 0.0), title_stack: default_title_stack(), weight: 700, faces: &ag_faces };
    let mut cache = WrapCache::default();
    let abox = agenda_boxes(&tree, &ctx, &mut measure, &mut cache);
    let list_sh = abox.iter().filter(|b| b.slot == "agday").map(|b| b.y + b.h).fold(0.0f64, f64::max) + ctx.sizes.list_pad_b;

    // Weather content tree: boot render, unlimited days, pinned now key (the V3 scenes never
    // ran a dock re-render — lite stays unlimited, the C7c gate's rule).
    let inp = json!({ "id": "v4-feed", "pres": {"now": true, "strip": true}, "limit": null, "pinnedNowKey": "2026-11-19", "aqi": payload["aqi"], "wx": payload["wx"] });
    let now_strip = render_weather(&inp, "2026-11-19");

    let stacks = FontSettings { font_preset: "default".into(), clock_text_font: Some("default".into()), weather_text_font: Some("default".into()), ..Default::default() }.area_stacks();
    let face = |stack: &str, weight: u32, px: f64| -> CalFaceAt {
        let m = rp.borrow_mut().measure("X", stack, weight, px as f32, 0.0);
        CalFaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
    };
    let faces = SbFaces { face: &face, stack_sans: stacks.weather, stack_display: stacks.weather_display, stack_mono: MONO_VAR_STACK, stack_clock: stacks.clock };
    let got = sidebar_layout(&sz, w, h, &now_strip["now"], &now_strip["strip"], &faces, &mut measure, list_sh, Classes::default());

    // Scene anchors.
    let app = &scene.app();
    let sb_path = scene.kid(app, "div", &[], Some("sidebar")).expect("#sidebar");
    let sb_rect = scene.rect_at(&sb_path).expect("#sidebar paints");
    let col_x = sb_rect[0];

    let mut boxes = Vec::new();
    let mut push_struct = |s: &'static str, id: Option<&str>, cls: &[&str], r: SbRect, local: bool| {
        if let Some(p) = scene.find_desc(app, "section", cls, id).or_else(|| scene.find_desc(app, "div", cls, id))
            && scene.rect_at(&p).is_some() {
                let off = if local { col_x } else { 0.0 };
                boxes.push(FeedBox { owner: p, class: s, old: None, new: [r.x + off, r.y, r.w, r.h] });
            }
    };
    push_struct("sidebar", Some("sidebar"), &[], got.sidebar.r, true);
    push_struct("clock", Some("clock"), &[], got.clock.r, true);
    push_struct("agenda", Some("agenda"), &[], got.agenda.r, true);
    push_struct("agendalist", Some("agendalist"), &[], got.agendalist.r, true);
    push_struct("weather", Some("weather"), &[], got.weather.r, true);
    push_struct("wxnow", Some("wxnow"), &[], got.wxnow.r, false);
    push_struct("wx14", Some("wx14"), &[], got.wx14.r, false);

    // wx14 rows: painted .wxday rects (model x is page-absolute like the C7c gate).
    let wx14_path = scene.find_desc(app, "div", &[], Some("wx14")).expect("#wx14 in scene");
    let row_paths = scene.kids_by(&wx14_path, "div", &["wxday"], None);
    // Same anchor rule as the calendar feed: #wx14 itself paints no rect item, so anchor the
    // model's (column-relative x, wx14-relative y) row stack on the first painted row's
    // captured top. Row ORDER, widths, and inter-row geometry stay 100% Rust-side.
    let dy = match (row_paths.first().and_then(|p| scene.rect_at(p)), got.rows.first()) {
        (Some(c0), Some(m0)) => c0[1] - m0.rect.y,
        _ => 0.0,
    };
    let mut rows_ok = true; // content-equality for the fixture join: every painted row <= 2px
    for (i, p) in row_paths.iter().enumerate() {
        let Some(mr) = got.rows.get(i) else { rows_ok = false; break };
        let abs = [mr.rect.x + col_x, mr.rect.y + dy, mr.rect.w, mr.rect.h];
        // .wxday rows are TEXT-DRIVEN (desc line counts): the sidebar gate's own rule is
        // structural-exact / misses within the 2px band — push and let the table bucket it.
        let Some(c) = scene.rect_at(p) else { continue }; // row not painted (culled) in this scene
        if !c.iter().zip(&abs).all(|(a, b)| (a - b).abs() <= 2.0) {
            rows_ok = false;
        }
        boxes.push(FeedBox { owner: p.clone(), class: "wxday", old: None, new: abs });
    }
    // Text-only kids (wxnow pills, wx14 row cells): explicit {old,new} via the C7c fixture.
    let fx_name = format!("{}/fixtures/layout/webkit_sidebar_geom_{}x{}.json", env!("CARGO_MANIFEST_DIR"), w as i64, h as i64);
    let fx: Value = serde_json::from_slice(&std::fs::read(&fx_name).unwrap()).unwrap();
    let profile = scene.v["profile"].as_str().unwrap_or("balanced");
    let pfx = match profile { "balanced" => "bal", other => other };
    let ph = fx["phases"].as_array().unwrap().iter().find(|p| p["phase"].as_str() == Some(format!("{pfx}-default").as_str())).expect("sidebar fixture phase for this profile");
    let kids_ok = rows_ok && near(&[sb_rect[0], sb_rect[1], sb_rect[2], sb_rect[3]], &[ph["sidebar"]["x"].as_f64().unwrap_or(0.0), ph["sidebar"]["y"].as_f64().unwrap_or(0.0), ph["sidebar"]["w"].as_f64().unwrap_or(0.0), ph["sidebar"]["h"].as_f64().unwrap_or(0.0)]);
    if kids_ok {
        let wxnow_p = scene.find_desc(app, "div", &[], Some("wxnow")).expect("#wxnow");
        let wabs = [got.wxnow.r.x, got.wxnow.r.y]; // proven page-absolute above
        // Fixture wxnowKids.pillsKids rects are wxnow-container-relative; the model's pill keys
        // (pill0..pillN) stack in the same order as the capture's painted .pill spans.
        let pills_fx = ph["wxnowKids"]["pillsKids"].as_array().cloned().unwrap_or_default();
        let pill_paths = match scene.find_desc(&wxnow_p, "span", &["wxpills"], None) {
            Some(wc) => scene.kids_by(&wc, "span", &["pill"], None),
            None => Vec::new(),
        };
        let fxrect = |e: &Value, ox: f64, oy: f64| -> Option<Rect> {
            Some([e["x"].as_f64()? + ox, e["y"].as_f64()? + oy, e["w"].as_f64()?, e["h"].as_f64()?])
        };
        let pills_model: Vec<&(String, SbRect)> = got.wxnow_kids.iter().filter(|(k, _)| k.starts_with("pill") && k.as_str() != "pills").collect();
        if pills_model.len() == pills_fx.len() && pills_model.len() == pill_paths.len() {
            for (i, (_, r)) in pills_model.iter().enumerate() {
                let Some(old) = pills_fx.get(i).and_then(|e| fxrect(e, wabs[0], wabs[1])) else { continue };
                boxes.push(FeedBox { owner: pill_paths[i].clone(), class: "wxnow-pill", old: Some(old), new: [r.x + col_x, r.y + wabs[1], r.w, r.h] });
            }
        }
        // wx14 row kids: fixture rows[i].kids rects are row-relative (rows themselves are
        // wx14-relative) -> absolute = row_abs + kid.
        for (i, p) in row_paths.iter().enumerate() {
            let Some(mr) = got.rows.get(i) else { continue };
            let row_abs = [mr.rect.x + col_x, mr.rect.y + dy];
            let Some(kobj) = ph["wx14Rows"].get(i).and_then(|rw| rw["kids"].as_object()) else { continue };
            for (cls, r) in &mr.kids {
                let tok = if cls.starts_with('\'') { &cls[1..cls.len() - 1] } else { cls.split_whitespace().last().unwrap_or(cls.as_str()) };
                let old = match kobj.get(cls.as_str()).or_else(|| kobj.get(tok)).and_then(|e| fxrect(e, row_abs[0], row_abs[1])) {
                    Some(o) => o,
                    None => continue,
                };
                let Some(kp) = scene.kid(p, "span", &[tok], None).or_else(|| scene.kid(p, "div", &[tok], None)) else { continue };
                boxes.push(FeedBox { owner: kp, class: "wxday-kid", old: Some(old), new: [r.x + row_abs[0], r.y + row_abs[1], r.w, r.h] });
            }
        }
    }
    let mut left_out = vec![
        ("#clock digits / #cdate / #ctime", "clock text chrome: height model exists (clock_height) but glyph boxes are chrome — left at WebKit position"),
        ("#wxnow .big / .meta text spans", "text runs of painted ancestors inherit the ancestor entry; standalone spans without a fixture join stay put"),
        ("weather icon svgs (#wxnow .ico, .ic)", "SVG paint items: rect equals the CSS icon slot; the icon CONTENT is T5 paint parity, not layout"),
        ("#compliment lane / #sun / #snapback / #cblaunch", "dashboard chrome: no layout box in the feed"),
    ];
    if !kids_ok {
        boxes.retain(|b| b.old.is_none());
        left_out.push(("wx14 row kids + wxnow pills", "C7c fixture phase and this scene disagree on the column/wxday rects — no trustworthy WebKit old — left at WebKit position"));
    }
    SurfaceFeed { surface: "sidebar", boxes, left_out }
}
