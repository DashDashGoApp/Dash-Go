//! Every control the console paints does something. Each one, on every page and inside every form,
//! is pressed on a fresh console, and has to send a request, change what is painted, or close it.
//! The one thing that may sit still is the choice already selected in a group whose others work.
mod cx_stub;
use cx_stub::{open, replay, tap_tag, Stub};
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps::control_tabs::Tab;
use dashgo_kiosk::kiosk::apps::control_ui::pages;
use dashgo_kiosk::render::Replay;
use std::collections::BTreeSet;

const VP: (f64, f64) = (1024.0, 600.0);

/// The states a page can be in beyond its first look.
fn states(slug: &str) -> Vec<Vec<&'static str>> {
    let more: &[&[&str]] = match slug {
        "msgs" => &[&["msg:add"], &["msg:add", "ui:kind:1"], &["msg:add", "ui:kind:2"], &["msg:add", "ui:kind:2", "msg:rec:xweeks"], &["msg:add", "ui:kind:2", "msg:rec:xmonths"], &["msg:edit:1"]],
        "dates" => &[&["msg:bday-add"], &["msg:celeb-edit:1"]],
        "builtins" => &[&["msg:drawer"]],
        "feeds" => &[&["msg:providers"], &["msg:feed-edit:9"]],
        "sched" => &[&["hsc:add:0"], &["hsc:add:0", "hsc:ekind:monthly-dates"], &["hsc:add:0", "hsc:ekind:nth-weekday"]],
        "sec" => &[&["set:sec:set-pin"]],
        "loc" => &[&["set:loc:edit"]],
        "people" => &[&["ui:person:p-a"], &["ui:person:p-a", "set:people:remove:p-a"], &["ui:person:p-a", "set:people:archive:p-a"], &["ui:person:p-a", "set:people:rename:p-a"], &["ui:person:p-a", "set:people:pin:p-a"]],
        "screen" => &[&["scr:off-time"], &["scr:on-time"]],
        "maps" => &[&["map:details"]],
        _ => &[],
    };
    std::iter::once(Vec::new()).chain(more.iter().map(|m| m.to_vec())).collect()
}

fn at(tab: Tab, slug: &str, state: &[&str], rp: &mut Replay) -> (Stub, Session) {
    let stub = Stub::start();
    let mut s = open(&stub, VP, rp);
    tap_tag(&mut s, rp, &format!("tab:{}", tab.slug()));
    if pages(tab).len() > 1 {
        tap_tag(&mut s, rp, &format!("nav:{}/{slug}", tab.slug()));
    }
    for t in state {
        tap_tag(&mut s, rp, t);
    }
    (stub, s)
}

fn frame(s: &Session, rp: &mut Replay) -> Vec<u8> {
    let base = serde_json::json!({ "viewport": { "w": VP.0, "h": VP.1 }, "items": [] });
    rp.paint(&dashgo_kiosk::render::Scene::from_json(&base).with_items(s.items.clone()));
    rp.pm.data().to_vec()
}

fn census(tab: Tab) {
    let mut rp = replay();
    let (mut pressed, mut dead) = (0, Vec::new());
    let mut seen = BTreeSet::new();
    for pg in pages(tab) {
        for state in states(pg.slug) {
            let (_stub, s) = at(tab, pg.slug, &state, &mut rp);
            let b = s.control_build.as_ref().expect("built");
            let tags: BTreeSet<String> = b.page_hits.full.iter().chain(b.hits.iter()).map(|h| h.tag.clone()).filter(|t| !matches!(t.as_str(), "ui:noop" | "osk:panel")).collect();
            let (mut inert, mut live) = (Vec::new(), Vec::new());
            for tag in tags {
                if !seen.insert((pg.slug, tag.clone())) {
                    continue;
                }
                pressed += 1;
                if works(tab, pg.slug, &state, &tag, &mut rp) { live.push(tag) } else { inert.push(tag) }
            }
            // `scr:step:off:30` and `scr:step:off:-30` are one group: all but the last part.
            let group = |t: &str| t.rsplit_once(':').map(|(g, _)| g.to_string());
            for t in inert {
                let selected = state.contains(&t.as_str()) || t == format!("tab:{}", tab.slug()) || t == format!("nav:{}/{}", tab.slug(), pg.slug);
                if !selected && !live.iter().any(|l| group(l) == group(&t)) {
                    dead.push(format!("{} {state:?} {t}", pg.slug));
                }
            }
        }
    }
    eprintln!("{}: {pressed} controls pressed", tab.slug());
    assert!(pressed > 5, "the census found the page's controls");
    assert!(dead.is_empty(), "controls that do nothing:\n{}", dead.join("\n"));
}

fn works(tab: Tab, slug: &str, state: &[&str], tag: &str, rp: &mut Replay) -> bool {
    let (stub, mut s) = at(tab, slug, state, rp);
    // Bring it on screen first, so the scroll is not mistaken for its effect.
    while !s.control_build.as_ref().unwrap().hits.iter().any(|h| h.tag == tag) {
        assert!(s.wheel_control(false, rp), "{slug} {state:?}: {tag} can never be reached");
    }
    let before = (stub.posts().len(), stub.gets().len(), frame(&s, rp));
    tap_tag(&mut s, rp, tag);
    s.control.as_ref().is_none_or(|c| c.closed) || tag == "close" || stub.posts().len() != before.0 || stub.gets().len() != before.1 || frame(&s, rp) != before.2
}

macro_rules! tabs {
    ($($name:ident => $tab:ident),*) => { $(#[test] fn $name() { census(Tab::$tab) })* };
}
tabs!(overview_has_no_dead_control => Overview, display_has_no_dead_control => Display, calendars_has_no_dead_control => Calendars,
    messages_has_no_dead_control => Content, settings_has_no_dead_control => Settings, system_has_no_dead_control => System);

/// A finger always gets an answer at once: every button-like control tints while it is held.
#[test]
fn every_button_shows_it_is_pressed() {
    use dashgo_kiosk::kiosk::control_press;
    let mut rp = replay();
    let mut still = BTreeSet::new();
    for tab in Tab::ALL {
        for pg in pages(tab) {
            for state in states(pg.slug) {
                let (_stub, s) = at(tab, pg.slug, &state, &mut rp);
                let hits: Vec<_> = s.control_build.as_ref().unwrap().hits.iter().map(|h| (h.tag.clone(), h.rect)).collect();
                let mut app = Some(s);
                for (tag, r) in hits {
                    if tag.starts_with("osk:") || tag == "ui:noop" {
                        continue;
                    }
                    if control_press::press(&mut app, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0).is_none() {
                        still.insert(format!("{} {tag}", pg.slug));
                    }
                    control_press::release(&mut app, 0);
                    control_press::tick(&mut app, 200, &mut rp);
                    let s = app.as_ref().unwrap();
                    let rest = &s.control_build.as_ref().unwrap().items;
                    assert!(s.items.len() == rest.len() && s.items.iter().zip(rest).all(|(a, b)| a.hash == b.hash), "{tag}: the pressed look stayed on");
                }
            }
        }
    }
    assert!(still.is_empty(), "no pressed look:\n{}", still.into_iter().collect::<Vec<_>>().join("\n"));
}
