//! FX104 gate — the day popup's ALL-DAY section and timeline grid survive a scroll.
//!
//! Dev-device symptom (owner report): in the Timeline view of a mixed day the all-day cards showed
//! no titles, and scrolling left a blank band where the all-day section had been while the timed
//! cards slid "under" it. Cause: `#popbody` was a plain `push_clip`, so the clips nested in its
//! content (the `.dt-allday` section, each `.dt-allday-card`, the `.dt-grid`'s `overflow:hidden`)
//! were frozen at the build offset while `popscroll::shift` moved the geometry under them.
//!
//! `tests/popup_allday.rs` only proves the title RUN exists in the display list; a run clipped away
//! still passes. This is a PIXEL gate on the frame the slot composes (`popscroll::painted`):
//! (1) scrolled to the top, every all-day title paints ink inside its moved card;
//! (2) scrolled down, the rows the all-day section vacated show the timeline (lines/cards/labels),
//!     not an empty band.
//!
//! Fonts are REQUIRED (no silent skip): a SKIP proves nothing in a RED→GREEN check.
use std::cell::RefCell;
use std::sync::Arc;

use dashgo_kiosk::kiosk::popscroll::{self, ScrollBox};
use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_popup_day, text_runs, DayText, DayView};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::json;
use tiny_skia::Pixmap;

const DAY_MS: i64 = 1_795_100_400_000; // 2026-11-19 00:00 America/Chicago
const HOUR: i64 = 3_600_000;

fn replay() -> RefCell<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn base() -> Scene {
    Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": [{
        "k": "b", "r": [0.0, 0.0, 1024.0, 600.0], "owner": "html.profile-lite[0]>body[0]", "pos": 0, "op": 1,
        "bg": "rgb(10,10,13)", "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    }]}))
}

fn paint(items: &[Arc<Item>], base: &Scene, rp: &RefCell<Replay>) -> Pixmap {
    let mut r = rp.borrow_mut();
    r.paint(&base.with_items(items.to_vec()));
    r.pm.clone()
}

/// Pixels in `[x0,y0,x1,y1]` whose luma exceeds `min` — "ink" against the dark popup.
fn ink(pm: &Pixmap, r: [f32; 4], min: f32) -> usize {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = ((r[0].ceil() as i32).clamp(0, w), (r[1].ceil() as i32).clamp(0, h));
    let (x1, y1) = ((r[2].floor() as i32).clamp(0, w), (r[3].floor() as i32).clamp(0, h));
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = pm.pixel(x as u32, y as u32).unwrap();
            let l = 0.299 * p.red() as f32 + 0.587 * p.green() as f32 + 0.114 * p.blue() as f32;
            if l > min { n += 1; }
        }
    }
    n
}

#[test]
fn all_day_titles_and_the_timeline_survive_a_scroll() {
    let rp = replay();
    let b = base();
    let table = StyleTable::load(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/styles_1024x600.json")).unwrap();
    let mut rows: Vec<(String, i64, Option<i64>, bool)> = vec![
        ("Holiday Alpha".into(), DAY_MS, Some(DAY_MS + 24 * HOUR), true),
        ("Birthday Beta".into(), DAY_MS, Some(DAY_MS + 24 * HOUR), true),
    ];
    for k in 0..6i64 {
        let s = DAY_MS + (9 + 2 * k) * HOUR;
        rows.push((format!("Event {k}"), s, Some(s + HOUR), false));
    }
    let events: Vec<_> = rows.iter().map(|(t, s, e, ad)| json!({"title": t, "startMs": s, "endMs": e, "allDay": ad})).collect();
    let evs: Vec<_> = rows.iter().map(|(_, s, e, ad)| (*s, *e, *ad)).collect();
    let z = Zone::load_named("America/Chicago");
    let day = json!({"d": 0, "events": events});
    let model = build_day_model(&z, DAY_MS, &evs, 1024.0, 600.0);
    let dt = DayText::of(&day, DAY_MS, &z);
    let pop = build_popup_day(&model, &dt, &table, &b, &mut rp.borrow_mut());
    let v = pop.views.iter().find(|v| v.view == DayView::Timeline).expect("the Timeline view");
    let mut sb = ScrollBox {
        body: [v.body[0] as f32, v.body[1] as f32, v.body[2] as f32, v.body[3] as f32],
        content_h: v.content_h as f32, base: v.base as f32, offset: v.base as f32, key: v.key.clone(),
    };
    assert!(v.base > 20.0, "non-vacuity: the view opens scrolled (base {}), so offset 0 moves the content", v.base);
    assert!(sb.max() > 200.0, "non-vacuity: the body scrolls (max {})", sb.max());
    let built = b.with_items(v.items.clone());
    let cards: Vec<[f32; 4]> = box_items(&built).into_iter().filter(|(o, _)| o.ends_with(">button.dt-allday-card[0]") || o.ends_with(">button.dt-allday-card[1]")).map(|(_, r)| r).collect();
    assert_eq!(cards.len(), 2, "two all-day cards are built");
    assert_eq!(text_runs(&built).iter().filter(|(o, _, _, _)| o.contains("dt-card-title")).count(), 2, "two all-day title runs");
    let grid = box_items(&built).into_iter().find(|(o, _)| o.ends_with(">div.dt-grid[0]")).map(|(_, r)| r).expect("grid");
    let port_top = sb.body[1];
    let port_bot = sb.body[1] + sb.body[3];

    // (1) offset 0: the content moves DOWN by `base`; each title must still paint inside its card.
    assert!(sb.set(0.0));
    let dy = sb.dy();
    let top = paint(&popscroll::painted(&v.items, Some(&sb)), &b, &rp);
    for (k, c) in cards.iter().enumerate() {
        // title line: card top + 11 .. + 35, from the text inset (18 px) to the card's right edge.
        let y0 = c[1] + dy + 11.0;
        let r = [c[0] + 18.0, y0.max(port_top), c[0] + c[2] - 4.0, (y0 + 24.0).min(port_bot)];
        if r[3] - r[1] < 12.0 { continue; }
        let n = ink(&top, r, 150.0);
        assert!(n > 40, "all-day card {k}: its title paints at offset 0 (bright px {n} in {r:?})");
    }

    // (2) scrolled 120 px past the open offset: the rows between the sticky bar and the grid's
    // BUILT top are where the all-day section was; the grid has moved up into them.
    assert!(sb.set(v.base as f32 + 120.0));
    let dy = sb.dy();
    let down = paint(&popscroll::painted(&v.items, Some(&sb)), &b, &rp);
    let band_top = (grid[1] + dy).max(port_top + 2.0); // FX105: the port starts below the bar
    let band = [grid[0] + 2.0, band_top, grid[0] + grid[2] - 2.0, grid[1].min(port_bot)];
    assert!(band[3] - band[1] > 40.0, "non-vacuity: the vacated band is tall enough to judge ({band:?})");
    let n = ink(&down, band, 60.0);
    assert!(n > 200, "the timeline fills the rows the all-day section vacated (ink px {n} in {band:?})");
}
