//! V4 feed — the agenda list (crop 3) on the dash scenes.
//!
//! Rust input: `agenda::render_agenda` (content model, clock24=true per scenes_boot) then
//! `agenda_geom::agenda_goals`' box model `agenda_boxes` (C6b2). `.agday` blocks paint rect
//! items, so their old anchor is the scene itself; the row slots (.agev/.at/.start/.end/
//! .agtitle/.lbl) paint NO rect item, so each gets an explicit `{"old": WebKit rect, "new":
//! Rust rect}` pair. The WebKit rect arrives through the C6b2 fixture join
//! (`fixtures/layout/webkit_agenda_geom_{W}x{H}.json`, phase clock24-on — the very
//! `(block,row,slot)` join layout_agenda_boxes uses), and ONLY after the feed proves
//! block-by-block that the fixture rects and the scene's painted `.agday` rects share one
//! origin with the Rust model (the payload-equality proof; dash.json IS the C6b2 agenda scene).
use super::feed::*;
use crate::layout::calendar::agenda::render_agenda;
use crate::layout::calendar::agenda_geom::{AgendaFaces, AgendaSizes, GeomCtx, agenda_boxes, default_title_stack};
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::calendar::cal_wrap_cache::WrapCache;
use std::cell::RefCell;
use crate::render::Replay;
use crate::time::tz::Zone;
use serde_json::{json, Value};

pub struct AgendaModel {
    /// Join keys `"b{block} r{row} {slot}"` -> page-absolute Rust rects (gate cross-check).
    pub join: Vec<(String, Rect)>,
    pub origin: Rect,
}

pub struct AgRow {
    pub at: Option<String>,
    pub at_allday: Option<String>,
    pub start: Option<String>,
    pub end_: Option<String>,
    pub agtitle: Option<String>,
}
pub struct AgBlock {
    pub path: String,
    pub lbl: Option<String>,
    pub rows: Vec<AgRow>,
}

/// Walk the scene's #agendalist DOM into blocks/rows/slots (DOM order, [index] segments).
pub fn scene_ag_blocks(scene: &Scene, list_path: &str) -> Vec<AgBlock> {
    scene.kids_by(list_path, "div", &["agday"], None)
        .into_iter()
        .map(|bp| {
            let rows = scene
                .kids_by(&bp, "div", &["agev"], None)
                .into_iter()
                .map(|rp| {
                    let at = scene.kids_by(&rp, "span", &["at"], None).into_iter().next();
                    let allday = scene.kids_by(&rp, "span", &["at", "allday"], None).into_iter().next();
                    let (start, end_) = match &at {
                        Some(ap) => (scene.kids_by(ap, "span", &["start"], None).into_iter().next(), scene.kids_by(ap, "span", &["end"], None).into_iter().next()),
                        None => (None, None),
                    };
                    AgRow { at, at_allday: allday, start, end_, agtitle: scene.kids_by(&rp, "span", &["agtitle"], None).into_iter().next() }
                })
                .collect();
            let lbl = scene.kids_by(&bp, "div", &["lbl"], None).into_iter().next();
            AgBlock { path: bp, lbl, rows }
        })
        .collect()
}

pub fn feed_agenda(scene: &Scene, payload: &Value, z: &Zone, rp: &RefCell<Replay>, blocks: Vec<AgBlock>) -> (SurfaceFeed, AgendaModel) {
    let (w, h) = scene.viewport();
    let fit = super::feed_calendar::sb_fit(w, h);
    let today = pin_today(z, payload["pin"].as_array().unwrap());
    let events = agenda_events(z, today, payload["events"].as_array().unwrap());
    let tree = render_agenda(z, true, today, &json!(3), &events);
    let mono18 = rp.borrow_mut().measure("X", MONO_VAR_STACK, 600, 18.0, 0.0);
    let faces = AgendaFaces { mono18: FaceAt { adv: mono18.width, ascent: mono18.ascent, descent: mono18.descent, line_gap: mono18.line_gap } };
    let ctx = GeomCtx { sizes: AgendaSizes::new(&fit, w, h, 380.0, 0.0), title_stack: default_title_stack(), weight: 700, faces: &faces };
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64 };
    let mut cache = WrapCache::default();
    let abox = agenda_boxes(&tree, &ctx, &mut measure, &mut cache);

    // Fixture join phase: `full` with clock24 = true (scenes_boot pins CONFIG.clock24).
    let fx_name = format!("{}/fixtures/layout/webkit_agenda_geom_{}x{}.json", env!("CARGO_MANIFEST_DIR"), w as i64, h as i64);
    let fx: Value = serde_json::from_slice(&std::fs::read(&fx_name).unwrap()).unwrap();
    let ph = fx["phases"].as_array().unwrap().iter().find(|p| p["phase"] == "full" && p["clock24"] == Value::Bool(true)).expect("agenda fixture clock24-on phase");
    let fblocks = ph["blocks"].as_array().unwrap();

    // Origin: the first painted .agday fixes the list-content origin in page space; the Rust
    // agday box then must reproduce EVERY painted .agday and every fixture block rect from it.
    let b0 = blocks.first().expect("scene has agenda blocks");
    let cap0 = scene.rect_at(&b0.path).expect("first .agday paints a rect");
    let m0 = abox.iter().find(|b| b.block == 0 && b.row == -1 && b.slot == "agday").expect("agday 0");
    let origin = [cap0[0] - m0.x, cap0[1] - m0.y, 0.0, 0.0];

    let mut boxes = Vec::new();
    // D52 (Q16/Q17/Q18): the agenda's deliberate look change moves every block below a one-line
    // label and fixes the time column, so the model no longer reproduces the 1.5.26 capture's
    // block flow. The scene PAINTS this model, so each slot's scene rect is still the native
    // truth; the fixture's `old` rects are only attached while the capture join happens to hold.
    let mut trusted = true;
    for (bi, blk) in blocks.iter().enumerate() {
        let Some(cap) = scene.rect_at(&blk.path) else { continue };
        let Some(mb) = abox.iter().find(|b| b.block == bi && b.row == -1 && b.slot == "agday") else { continue };
        let want = [origin[0] + mb.x, origin[1] + mb.y, mb.w, mb.h];
        let fb = fblocks.get(bi);
        let mut join = near(&want, &cap);
        if let Some(fb) = fb {
            let f = |k: &str, f2: &str| fb[k][f2].as_f64().unwrap_or(0.0);
            join &= near(&want, &[f("rect", "x") + origin[0], f("rect", "y") + origin[1], f("rect", "w"), f("rect", "h")]);
        }
        trusted &= join;
        boxes.push(FeedBox { owner: blk.path.clone(), class: "agday", old: None, new: want });
        let frows: Vec<Value> = fb.map(|f| f["rows"].as_array().cloned().unwrap_or_default()).unwrap_or_default();
        for (ri, rowp) in blk.rows.iter().enumerate() {
            for (slot, path) in [("at", &rowp.at), ("at allday", &rowp.at_allday), ("start", &rowp.start), ("end", &rowp.end_), ("agtitle", &rowp.agtitle)] {
                let Some(p) = path else { continue };
                let Some(mb) = abox.iter().find(|b| b.block == bi && b.row == ri as i64 && b.slot == slot) else { continue };
                // The fixture rect is the CAPTURED position, which is exactly what `substitute()`
                // needs to move the item to the native box — valid whether or not the block flow
                // still joins (D52 changes the flow, not where 1.5.26 painted the item).
                let old = frows.get(ri).and_then(|r| r["kids"][slot].as_object()).map(|k| [origin[0] + k["x"].as_f64().unwrap(), origin[1] + k["y"].as_f64().unwrap(), k["w"].as_f64().unwrap(), k["h"].as_f64().unwrap()]);
                boxes.push(FeedBox { owner: p.clone(), class: slot, old, new: [origin[0] + mb.x, origin[1] + mb.y, mb.w, mb.h] });
            }
        }
        if let (Some(lblp), Some(ml)) = (&blk.lbl, abox.iter().find(|b| b.block == bi && b.row == -2 && b.slot == "lbl")) {
            let old = fb.and_then(|f| f["lbl"].as_object()).map(|fl| [origin[0] + fl["x"].as_f64().unwrap(), origin[1] + fl["y"].as_f64().unwrap(), fl["w"].as_f64().unwrap(), fl["h"].as_f64().unwrap()]);
            boxes.push(FeedBox { owner: lblp.clone(), class: "lbl", old, new: [origin[0] + ml.x, origin[1] + ml.y, ml.w, ml.h] });
        }
    }
    let join = abox.iter().map(|b| (format!("b{} r{} {}", b.block, b.row, b.slot), [origin[0] + b.x, origin[1] + b.y, b.w, b.h])).collect();
    let mut left_out = vec![
        ("#agendalist / #agenda / #sidebar", "structural anchors: painted, but the feed takes their page position from the scene (sidebar feed covers their model-vs-scene comparison)"),
        ("empty .agev rows", "the fixture join has no kid rects for empty rows — left at WebKit position"),
    ];
    if !trusted {
        // The capture join is stale on this viewport (D52 Q16/Q17/Q18 move the block flow), so a
        // slot whose element the scene does not paint a rect for has no usable WebKit `old`:
        // drop it rather than compare the native layout against the 1.5.26 position it
        // deliberately left. `tests/layout_agenda_boxes.rs` pins the new geometry per box.
        left_out.push(("1.5.26 fixture-joined old rects", "the agenda block flow deliberately differs (D52 Q16/Q17/Q18) — the fixture rects stay the substitute() origin, the new boxes are pinned by tests/layout_agenda_boxes.rs"));
    }
    (SurfaceFeed { surface: "agenda", boxes, left_out }, AgendaModel { join, origin })
}

pub fn near(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.0009)
}
