//! What the console costs on a Pi: builds per interaction, and a long page under a dragging finger.
mod cx_stub;
use cx_stub::{open, replay, tap_tag, Stub, NOW};
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::control_press;
use dashgo_kiosk::render::Replay;
use serde_json::json;
use std::time::Instant;

/// Builds taken by one press, its answers not included.
fn cost(s: &mut Session, rp: &mut Replay, tag: &str) -> u32 {
    let r = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == tag).unwrap_or_else(|| panic!("no {tag}")).rect;
    let b = s.builds;
    s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
    s.builds - b
}

#[test]
fn an_interaction_costs_one_build_and_a_scroll_none() {
    for vp in [(1920.0, 1080.0), (1024.0, 600.0)] {
        let (stub, mut rp) = (Stub::with(many), replay());
        let mut s = open(&stub, vp, &mut rp);
        assert_eq!(cost(&mut s, &mut rp, "tab:overview"), 0, "the tab already open");
        for tag in ["tab:calendars", "nav:calendars/layout", "nav:calendars/cals", "tab:content", "nav:content/builtins", "msg:drawer", "tab:display"] {
            assert!(cost(&mut s, &mut rp, tag) <= 1, "{vp:?}: {tag} built more than once");
            s.settle_ctl(2_000, &mut rp);
        }
        tap_tag(&mut s, &mut rp, "tab:calendars");
        tap_tag(&mut s, &mut rp, "nav:calendars/cals");
        let b = s.builds;
        assert!(s.wheel_control(false, &mut rp) && s.wheel_control(true, &mut rp), "{vp:?}: the list scrolls");
        let r = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "tab:content").unwrap().rect;
        let mut opt = Some(s);
        assert!(control_press::press(&mut opt, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0).is_some());
        control_press::release(&mut opt, 0);
        assert!(control_press::tick(&mut opt, 200, &mut rp).is_some());
        assert_eq!(opt.unwrap().builds, b, "{vp:?}: scrolling and the pressed look repaint in place");
    }
}

/// Sixty calendars: far past any household, so the page is several screens long.
fn many(r: &mut serde_json::Value) {
    let list = (0..60).map(|i| json!({ "name": format!("Calendar number {i}"), "url": format!("calendars/c{i}.ics"), "color": "#7fc4c4", "kind": "local", "enabled": i % 3 != 0 })).collect::<Vec<_>>();
    r["/api/calendars/manage"]["calendars"] = json!(list);
}

#[test]
fn a_long_page_keeps_up_with_a_finger() {
    let (stub, mut rp) = (Stub::with(many), replay());
    let mut s = open(&stub, (1920.0, 1080.0), &mut rp);
    tap_tag(&mut s, &mut rp, "tab:calendars");
    tap_tag(&mut s, &mut rp, "nav:calendars/cals");
    tap_tag(&mut s, &mut rp, "nav:calendars/layout");
    let t = Instant::now();
    assert_eq!(cost(&mut s, &mut rp, "nav:calendars/cals"), 1);
    let build = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let moved = (0..60).filter(|_| s.scroll_by(8.0, &mut rp)).count();
    let drag = t.elapsed().as_secs_f64() * 1e3 / 60.0;
    eprintln!("build {build:.1} ms, {drag:.2} ms per drag event, {moved} moved");
    assert!(moved > 30, "the page is long enough to drag");
    assert!(build < 75.0, "a rebuild took {build:.1} ms");
    assert!(drag < 5.0, "a drag event took {drag:.2} ms: the queue would never drain");
}

/// Scrolling moves what is painted in place; the picture is the one a rebuild at that offset paints.
#[test]
fn a_scrolled_page_is_the_page_a_rebuild_paints() {
    let paint = |s: &Session, rp: &mut Replay| {
        let base = json!({ "viewport": { "w": 1920.0, "h": 1080.0 }, "items": [] });
        rp.paint(&dashgo_kiosk::render::Scene::from_json(&base).with_items(s.items.clone()));
        rp.pm.data().to_vec()
    };
    for vp in [(1920.0, 1080.0), (1024.0, 600.0)] {
        let (stub, mut rp) = (Stub::with(many), replay());
        let mut s = open(&stub, vp, &mut rp);
        tap_tag(&mut s, &mut rp, "tab:calendars");
        // Part of the way, then back a little, then to the very end.
        for steps in [&[7.3, 211.0, 96.5][..], &[-33.4], &[1e6]] {
            for d in steps {
                assert!(s.scroll_by(*d, &mut rp));
            }
            let moved = paint(&s, &mut rp);
            // Opening a section and closing it again is two rebuilds at this same offset.
            let (b, at) = (s.builds, s.control.as_ref().unwrap().scroll);
            let tag = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag.starts_with("ui:cal:")).unwrap().tag.clone();
            for _ in 0..2 {
                cost(&mut s, &mut rp, &tag);
            }
            assert!(s.builds > b && s.control.as_ref().unwrap().scroll == at, "{vp:?}: rebuilt in place");
            assert!(moved == paint(&s, &mut rp), "{vp:?} at {at}: the scrolled picture differs from a rebuild");
        }
    }
}
