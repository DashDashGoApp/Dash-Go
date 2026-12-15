//! FX105 gate — the day popup's scroll content stays inside its PORT: never over the header, the
//! pinned `+ Add event` row or the Timeline/List bar, and never outside `#pop`'s frame.
//!
//! Dev-device symptom (owner report): with the writeback row on, scrolled timeline content showed
//! behind the `+ Add event` button and the view toggle, and ran past the popup's frame. Causes:
//! the content painted AFTER the (non-moving) bar/row inside a port that started at the body top,
//! and the panel was derived from the sticky bar's scrolled position, so it sat `base` px too high
//! while the body port did not.
//!
//! PIXEL gate on the composed frame (`popscroll::painted`), at several scroll offsets, for both
//! views: every pixel OUTSIDE the port equals the CHROME-ONLY frame (the same items minus the
//! scrolled subtree). Non-vacuity: inside the port the frames differ, and the content does move.
//! Fonts are REQUIRED (no silent skip).
use std::cell::RefCell;
use std::sync::Arc;

use dashgo_kiosk::kiosk::popscroll::{self, ScrollBox};
use dashgo_kiosk::layout::day_timeline::build_day_model;
use dashgo_kiosk::render::{load_faces, Item, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_popup_day_wb, DayText};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::json;
use tiny_skia::Pixmap;

const DAY_MS: i64 = 1_795_100_400_000; // 2026-11-19 00:00 America/Chicago
const HOUR: i64 = 3_600_000;

fn paint(items: &[Arc<Item>], base: &Scene, rp: &RefCell<Replay>) -> Pixmap {
    let mut r = rp.borrow_mut();
    r.paint(&base.with_items(items.to_vec()));
    r.pm.clone()
}

/// Pixels that differ, split into (outside the port, inside it). A pixel counts as inside when its
/// square touches the port at all — the port's fractional edges anti-alias.
fn diff(a: &Pixmap, b: &Pixmap, port: [f32; 4]) -> (usize, usize) {
    let (x0, y0) = (port[0].floor() as i64, port[1].floor() as i64);
    let (x1, y1) = ((port[0] + port[2]).ceil() as i64, (port[1] + port[3]).ceil() as i64);
    let (mut out, mut inn) = (0, 0);
    for y in 0..a.height() {
        for x in 0..a.width() {
            if a.pixel(x, y) != b.pixel(x, y) {
                let inside = (x as i64) >= x0 && (x as i64) < x1 && (y as i64) >= y0 && (y as i64) < y1;
                if inside { inn += 1 } else { out += 1 }
            }
        }
    }
    (out, inn)
}

#[test]
fn day_popup_content_stays_inside_its_port_at_every_offset() {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    let rp = RefCell::new(Replay::new(load_faces(&dir)));
    let (vw, vh) = (1920.0, 1080.0);
    let base = Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": [{
        "k": "b", "r": [0.0, 0.0, vw, vh], "owner": "html.profile-lite[0]>body[0]", "pos": 0, "op": 1,
        "bg": "rgb(10,10,13)", "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    }]}));
    let table = StyleTable::load(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/styles_1920x1080.json")).unwrap();
    let mut rows: Vec<(String, i64, Option<i64>, bool)> = vec![("Holiday Alpha".into(), DAY_MS, Some(DAY_MS + 24 * HOUR), true)];
    for k in 0..12i64 {
        let s = DAY_MS + (6 + k) * HOUR;
        rows.push((format!("Event {k}"), s, Some(s + HOUR), false));
    }
    let events: Vec<_> = rows.iter().map(|(t, s, e, ad)| json!({"title": t, "startMs": s, "endMs": e, "allDay": ad})).collect();
    let evs: Vec<_> = rows.iter().map(|(_, s, e, ad)| (*s, *e, *ad)).collect();
    let z = Zone::load_named("America/Chicago");
    let day = json!({"d": 0, "events": events});
    let model = build_day_model(&z, DAY_MS, &evs, vw, vh);
    let dt = DayText::of(&day, DAY_MS, &z);
    let pop = build_popup_day_wb(&model, &dt, &table, &base, &mut rp.borrow_mut(), true);
    assert_eq!(pop.views.len(), 2, "Timeline and List views");
    for v in &pop.views {
        let built = base.with_items(v.items.clone());
        let add = box_items(&built).into_iter().find(|(o, _)| o.ends_with(">button.calendar-writeback-btn.primary[0]")).map(|(_, r)| r)
            .expect("the + Add event button is painted");
        let bar = box_items(&built).into_iter().find(|(o, _)| o.ends_with(">div.dt-viewtoggle[0]")).map(|(_, r)| r).expect("toggle");
        let pan = box_items(&built).into_iter().find(|(o, _)| o.ends_with(">div.daytimelinepop#pop[0]")).map(|(_, r)| r).expect("panel");
        let port = [v.body[0] as f32, v.body[1] as f32, v.body[2] as f32, v.body[3] as f32];
        assert!(port[1] >= add[1] + add[3] && port[1] >= bar[1] + bar[3], "{:?}: the port starts below the add button and the toggle", v.view);
        assert!((port[1] + port[3] - (pan[1] + pan[3] - 1.0)).abs() < 0.01, "{:?}: the port ends at #pop's inner bottom edge", v.view);
        let mut sb = ScrollBox { body: port, content_h: v.content_h as f32, base: v.base as f32, offset: v.base as f32, key: v.key.clone() };
        assert!(sb.max() > 100.0, "non-vacuity: the {:?} view scrolls (max {})", v.view, sb.max());
        let prefix = format!("{}>", v.key);
        let chrome: Vec<Arc<Item>> = v.items.iter().filter(|it| !it.owner.as_deref().is_some_and(|o| o.starts_with(&prefix))).cloned().collect();
        let bare = paint(&chrome, &base, &rp);
        let max = sb.max();
        let mut seen = Vec::new();
        for off in [0.0, v.base as f32, (v.base as f32 + 150.0).min(max), max] {
            sb.set(off);
            let f = paint(&popscroll::painted(&v.items, Some(&sb)), &base, &rp);
            let (out, inn) = diff(&f, &bare, port);
            assert_eq!(out, 0, "{:?} at scrollTop {off}: {out} px of scroll content painted outside the port", v.view);
            assert!(inn > 1000, "{:?} at scrollTop {off}: the content paints inside the port ({inn} px)", v.view);
            seen.push(f);
        }
        assert!(seen[0].data() != seen[3].data(), "{:?}: scrolling moves the content", v.view);
    }
}
