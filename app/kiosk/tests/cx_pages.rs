//! The Dashboard Control console, page by page, against a loopback server: every page opens from its
//! list entry, reads its data and paints. `CX_SHOTS=<dir>` also writes each page as a PNG.
mod cx_stub;
use cx_stub::{open, replay, shot, tap_tag, Stub};
use dashgo_kiosk::kiosk::apps::control_tabs::Tab;
use dashgo_kiosk::kiosk::apps::control_ui::pages;

const SIZES: [(f64, f64); 2] = [(1920.0, 1080.0), (1024.0, 600.0)];

#[test]
fn every_page_opens_and_paints_at_both_sizes() {
    let only = std::env::var("CX_ONLY").unwrap_or_default();
    for vp in SIZES {
        let stub = Stub::start();
        let mut rp = replay();
        let mut s = open(&stub, vp, &mut rp);
        for tab in Tab::ALL {
            for pg in pages(tab) {
                if !only.is_empty() && !only.split(',').any(|o| o == pg.slug) {
                    continue;
                }
                tap_tag(&mut s, &mut rp, &format!("tab:{}", tab.slug()));
                if pages(tab).len() > 1 {
                    tap_tag(&mut s, &mut rp, &format!("nav:{}/{}", tab.slug(), pg.slug));
                }
                s.settle_ctl(2_000, &mut rp);
                let b = s.control_build.as_ref().expect("built");
                assert!(b.hits.iter().any(|h| h.tag == "close"), "{}: no way out", pg.slug);
                shot(&s, &mut rp, vp, &format!("{}-{}", vp.0 as i64, pg.slug));
            }
        }
    }
}

/// Open `slug`, press `tags` in order, and hand back the session.
fn at(stub: &Stub, vp: (f64, f64), tab: &str, slug: &str, tags: &[&str], rp: &mut dashgo_kiosk::render::Replay) -> dashgo_kiosk::kiosk::app_route::Session {
    let mut s = open(stub, vp, rp);
    tap_tag(&mut s, rp, &format!("tab:{tab}"));
    tap_tag(&mut s, rp, &format!("nav:{tab}/{slug}"));
    for t in tags {
        tap_tag(&mut s, rp, t);
    }
    s
}

#[test]
fn the_forms_inside_a_page_open_and_paint() {
    let cases: [(&str, &str, &str, &[&str]); 12] = [
        ("compose", "content", "msgs", &["msg:add"]),
        ("compose-while", "content", "msgs", &["msg:add", "ui:kind:1"]),
        ("compose-sched", "content", "msgs", &["msg:add", "ui:kind:2", "msg:rec:xmonths"]),
        ("birthday", "content", "dates", &["msg:bday-add"]),
        ("builtins-open", "content", "builtins", &["msg:drawer"]),
        ("providers", "content", "feeds", &["msg:providers"]),
        ("payday", "calendars", "sched", &["hsc:add:0"]),
        ("pin-set", "control", "sec", &["set:sec:set-pin", "set:sec:pin:4"]),
        ("person", "control", "people", &["ui:person:p-a"]),
        ("person-remove", "control", "people", &["ui:person:p-a", "set:people:remove:p-a"]),
        ("times", "display", "screen", &["scr:off-time"]),
        ("maps-details", "display", "maps", &["map:details"]),
    ];
    for vp in SIZES {
        for (name, tab, slug, tags) in cases {
            let stub = Stub::start();
            let mut rp = replay();
            let s = at(&stub, vp, tab, slug, tags, &mut rp);
            shot(&s, &mut rp, vp, &format!("{}-x-{name}", vp.0 as i64));
        }
    }
}

/// The text measurement cache is a cost, never a look: cold, warm and emptied builds agree.
#[test]
fn the_measurement_cache_never_changes_a_page() {
    let (stub, mut rp) = (Stub::start(), replay());
    let mut s = open(&stub, SIZES[0], &mut rp);
    for (tab, slug) in [("display", "type"), ("calendars", "cals"), ("content", "msgs"), ("system", "update")] {
        tap_tag(&mut s, &mut rp, &format!("tab:{tab}"));
        tap_tag(&mut s, &mut rp, &format!("nav:{tab}/{slug}"));
        let mut frames = Vec::new();
        for cold in [true, false] {
            if cold {
                rp.drop_measurements();
            }
            // A tab press rebuilds the console.
            tap_tag(&mut s, &mut rp, &format!("nav:{tab}/{slug}"));
            let base = serde_json::json!({ "viewport": { "w": 1920.0, "h": 1080.0 }, "items": [] });
            rp.paint(&dashgo_kiosk::render::Scene::from_json(&base).with_items(s.items.clone()));
            frames.push(rp.pm.data().to_vec());
        }
        assert!(frames[0] == frames[1], "{slug} paints differently on a warm cache");
    }
}
