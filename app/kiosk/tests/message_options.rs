#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F5 gate — the MESSAGE OPTIONS popup (`#pop.messagepop`): the WebKit capture, the triple-tap
//! trigger, the exact prefs document `Show fewer like this` writes, the exact delete request
//! `Remove this message` posts, and dismissal.
//!
//! Ground truth: `fixtures/visual/scenes/msgopt_{1920x1080,1024x600}.json` — `openMessageOptionsPopup`
//! (`messages-options.js:180-193`) on one synthetic rotating item (`custom`, id `msg-1`).
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use dashgo_kiosk::kiosk::{actions, msgopts, overlay};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_dashboard, build_popup_message, data_from_payload, text_runs, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

const ITEM: &str = "Remember to water the greenhouse seedlings.";

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }
fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS is required") };
    RefCell::new(Replay::new(load_faces(&dir)))
}
fn table(vp: &str) -> StyleTable { StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table") }

fn base_scene(vp: &str, profile: &str, table: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let (vw, vh) = (table.viewport[0] as f64, table.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, table, rp).scene
}

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;

fn join(cap: &Value, built: &Map) -> (usize, usize, Vec<String>) {
    let (mut total, mut matched, mut misses) = (0, 0, Vec::new());
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("b") || !o.contains("div.show#scrim[7]") { continue; }
        let Some(r) = it["r"].as_array() else { continue };
        let c: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
        total += 1;
        match built.get(o) {
            Some(b) if (0..4).map(|i| (b[i] - c[i]).abs()).fold(0.0f64, f64::max) <= 1.0 => matched += 1,
            b => misses.push(format!("{o}: webkit {c:?} vs built {b:?}")),
        }
    }
    (matched, total, misses)
}

fn text_join(cap: &Value, built: &HashMap<String, (String, f32, f32)>, boxes: &Map) -> (usize, usize, Vec<String>) {
    let (mut total, mut matched, mut misses) = (0, 0, Vec::new());
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // One DOM text node may be painted as several WRAPPED runs (`~t0`, `~t1`, ...): join them with a
    // single space (CSS `white-space:normal`) and take the first line's origin.
    let node = |owner: &str| -> Option<(String, f32, f32)> {
        let base = owner.split("~t").next()?;
        let mut parts: Vec<(usize, &(String, f32, f32))> = built
            .iter()
            .filter_map(|(k, v)| Some((k.strip_prefix(base)?.strip_prefix("~t")?.parse::<usize>().ok()?, v)))
            .collect();
        parts.sort_by_key(|(i, _)| *i);
        let s = parts.iter().map(|(_, (s, _, _))| s.as_str()).collect::<Vec<_>>().join(" ");
        let (_, v) = *parts.first()?;
        let (_, x, y) = *v;
        Some((s, x, y))
    };
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str() else { continue };
        if it["k"].as_str() != Some("t") || !o.contains("div.show#scrim[7]") { continue; }
        let want = it["s"].as_str().unwrap_or("");
        let first = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let last = it["g"].as_array().and_then(|g| g.last()).expect("glyph run");
        let (cx, cy) = (first[1].as_f64().unwrap(), first[2].as_f64().unwrap());
        total += 1;
        let Some((s, bx, by)) = node(o) else { misses.push(format!("{o}: no built run for {want:?}")); continue };
        if norm(&s) != norm(want) {
            misses.push(format!("{o}: text {s:?} vs {want:?}"));
            continue;
        }
        if o.contains("button.msgpopbtn") {
            // A CENTRED label: WebKit's ink midpoint must be the button cell's midpoint (the cell
            // itself is joined box-for-box above). The painted advance is synthesised at weight 850,
            // so the run's own origin is not a 1.5 px witness — its CENTRE is.
            let cell = boxes.get(o.split("~t").next().unwrap_or("")).map(|r| r[0] + r[2] / 2.0);
            let cap_mid = (cx + last[1].as_f64().unwrap() + last[3].as_f64().unwrap_or(0.0)) / 2.0;
            match cell {
                Some(c) if (cap_mid - c).abs() <= 1.5 => matched += 1,
                c => misses.push(format!("{o}: label midpoint {cap_mid} vs cell {c:?}")),
            }
            continue;
        }
        let d = (bx as f64 - cx).abs().max(by as f64 - cy).abs();
        if d <= 1.5 { matched += 1 } else { misses.push(format!("{o}: webkit {want:?}@({cx}, {cy}) vs built {s:?}@({bx}, {by})")) }
    }
    (matched, total, misses)
}

fn message_options_matches_the_capture() {
    for (vp, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let tb = table(vp);
        let rp = replay();
        let base = base_scene(vp, profile, &tb, &mut rp.borrow_mut());
        let pop = { let mut r = rp.borrow_mut(); build_popup_message(ITEM, "custom", "", true, &tb, &base, &mut r) };
        let full = base.with_items(pop.items.clone());
        let boxes: Map = box_items(&full).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect();
        let texts: HashMap<String, (String, f32, f32)> = text_runs(&full).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect();
        let cap = json(&fix(&format!("scenes/msgopt_{vp}.json")));
        let (m, t, miss) = join(&cap, &boxes);
        println!("msgopt@{vp}: boxes {m}/{t}");
        assert!(t >= 8, "only {t} captured popup boxes — join vacuous");
        assert_eq!(m, t, "msgopt@{vp}: box misses:\n{}", miss.join("\n"));
        let (mt, tt, tmiss) = text_join(&cap, &texts, &boxes);
        println!("msgopt@{vp}: text {mt}/{tt}");
        assert!(tt >= 8, "only {tt} captured text runs — join vacuous");
        assert_eq!(mt, tt, "msgopt@{vp}: text misses:\n{}", tmiss.join("\n"));
        // The panel is the messagepop width, not the generic 560.
        assert!((pop.panel[2] - 660.0).abs() <= 1.0, "panel {:?} is not 660 wide", pop.panel);
        assert_eq!(pop.hits.len(), 4, "four buttons: Skip, Fewer, Remove, Cancel");
        // Mutation: a 2 px origin shift must fail the box join.
        let shifted: Map = boxes.iter().map(|(o, r)| (o.clone(), [r[0] + 2.0, r[1], r[2], r[3]])).collect();
        let (m2, t2, _) = join(&cap, &shifted);
        assert!(m2 < t2, "a 2 px shift did not fail the gate ({m2}/{t2})");
    }
}

#[test]
fn remove_button_tracks_the_item_kind() {
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    // `messageActionFor`: no id => no action => the warn button is hidden (`:172`).
    let pop = { let mut r = rp.borrow_mut(); build_popup_message(ITEM, "custom", "", false, &tb, &base, &mut r) };
    assert_eq!(pop.hits.len(), 3, "without a server action there are three buttons");
    assert!(!pop.hits.iter().any(|(a, _)| *a == dashgo_kiosk::scene_build::MsgAct::Remove));
    assert_eq!(dashgo_kiosk::scene_build::popup_message::remove_label("custom"), "Remove this message");
    assert_eq!(dashgo_kiosk::scene_build::popup_message::remove_label("feed"), "Hide this pulled item");
    assert_eq!(dashgo_kiosk::scene_build::popup_message::kind_label("custom", ""), "personal message");
    assert_eq!(dashgo_kiosk::scene_build::popup_message::kind_label("feed", "inbox"), "inbox message");
}

#[test]
fn triple_tap_opens_and_the_buttons_resolve() {
    // Trigger: the lane's own gesture table resolves a triple on `#compliment` to MessageOptions,
    // and a press on the popup's own buttons resolves to their action (`messages-options.js:196-224`).
    let key = "html[0]>body[0]>section.has-app-launcher#compliment[0]";
    let a = actions::resolve_gesture_only(key, actions::TapGesture::TripleTap).expect("triple tap resolves");
    assert_eq!(a, actions::Action::MessageOptions);
    assert!(
        actions::resolve_gesture_only("html[0]>body[0]>section.has-app-launcher#compliment[0]>button.cb-launch#cblaunch[0]", actions::TapGesture::TripleTap)
            .is_none(),
        "the launcher button never counts (messages-options.js:196-198)"
    );
    let scene_base = "html[0]>body[0]>div.show#scrim[7]>div.messagepop#pop[0]>div#popbody[1]>div.msgpopactions[2]";
    for (cls, want) in [
        ("button.msgpopbtn.primary[0]", actions::Action::MessagePopupSkip),
        ("button.msgpopbtn[1]", actions::Action::MessagePopupFewer),
        ("button.msgpopbtn.warn[2]", actions::Action::MessagePopupRemove),
        ("button.msgpopbtn.ghost[3]", actions::Action::MessagePopupCancel),
    ] {
        let k = format!("{scene_base}>{cls}");
        let a = actions::resolve_gesture_only(&k, actions::TapGesture::Tap);
        assert_eq!(a, Some(want), "a press on {cls} is that button");
    }
}

#[test]
fn show_fewer_writes_the_prefs_document_byte_for_byte() {
    let dir = std::env::temp_dir().join(format!("dashgo-f5-prefs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &dir) };
    // `showFewerMessagesLike`: `less[cat] = clamp(cur*0.65, 0.25, 1)` (`messages-core.js:198-199`).
    let first = msgopts::fewer("custom").expect("prefs write");
    assert_eq!(first, "{\"less\":{\"custom\":0.65}}", "the document is `to_prefs_json`, exactly");
    let on_disk = std::fs::read_to_string(dir.join("dashboard-messageCategoryPrefs-v1.json")).unwrap();
    assert_eq!(on_disk, first, "the file carries the same bytes the importer's shape expects");
    let second = msgopts::fewer("custom").expect("prefs write");
    assert_eq!(second, "{\"less\":{\"custom\":0.42250000000000004}}", "0.65 * 0.65, as JS computes it");
    assert_eq!(msgopts::fewer(""), Ok(String::new()), "a kindless item writes nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remove_posts_the_exact_request() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = vec![0u8; 4096];
        let k = s.read(&mut buf).unwrap_or(0);
        let _ = tx.send(String::from_utf8_lossy(&buf[..k]).to_string());
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}\n");
    });
    msgopts::use_port(Some(port));
    msgopts::remove("custom", "msg-1", "").expect("the server accepts it");
    let req = rx.recv().unwrap();
    let mut lines = req.split("\r\n");
    assert_eq!(lines.next().unwrap(), "POST /api/compliments/delete HTTP/1.1");
    let body = req.split("\r\n\r\n").nth(1).unwrap_or("");
    assert_eq!(body, "{\"id\":\"msg-1\"}", "the body is `messageActionFor`'s own JSON");
    // A default message hides via its defaultKey instead (`messages-options.js:2`).
    let l2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let p2 = l2.local_addr().unwrap().port();
    let (tx2, rx2) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = l2.accept().unwrap();
        let mut buf = vec![0u8; 4096];
        let k = s.read(&mut buf).unwrap_or(0);
        let _ = tx2.send(String::from_utf8_lossy(&buf[..k]).to_string());
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}\n");
    });
    msgopts::use_port(Some(p2));
    msgopts::remove("default", "", "dk-9").expect("default toggle");
    let req = rx2.recv().unwrap();
    assert!(req.starts_with("POST /api/compliments/defaults/toggle HTTP/1.1"), "{req}");
    assert_eq!(req.split("\r\n\r\n").nth(1).unwrap_or(""), "{\"key\":\"dk-9\",\"removed\":true}");
    msgopts::use_port(None);
}

#[test]
fn skip_once_is_one_shot_and_dismissal_closes() {
    assert!(!msgopts::take_skip(), "nothing is pending at rest");
    msgopts::request_skip();
    assert!(msgopts::take_skip(), "a forced pick is taken once");
    assert!(!msgopts::take_skip(), "and never twice");

    // Dismissal: the popup is a modal slot — Escape closes it, a tap outside closes it, a tap inside
    // the panel does not (`overlay`'s own contract, `openScrim`/`closeScrim`).
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let pop = { let mut r = rp.borrow_mut(); build_popup_message(ITEM, "custom", "", true, &tb, &base, &mut r) };
    let mut slot = overlay::OverlaySlot::new();
    slot.open(overlay::Overlay::new(overlay::OverlayKind::MessagePopup, pop.items.clone(), pop.panel).with_dismiss(pop.close));
    assert!(slot.is_open());
    // A press inside the panel is consumed: the surface stays.
    let (x, y) = (pop.panel[0] + 40.0, pop.panel[1] + 60.0);
    overlay::on_tap(&mut slot, x, y);
    assert!(slot.is_open(), "a press inside the panel keeps it up");
    overlay::on_tap(&mut slot, 4.0, 4.0);
    assert!(!slot.is_open(), "a press outside the panel dismisses");

    let mut slot = overlay::OverlaySlot::new();
    slot.open(overlay::Overlay::new(overlay::OverlayKind::MessagePopup, pop.items.clone(), pop.panel).with_dismiss(pop.close));
    let esc = dashgo_kiosk::input::xevents::InputEvent::Key {
        key: dashgo_kiosk::input::keys::KeyEvent { key: dashgo_kiosk::input::keys::Key::Escape, code: 0, ctrl: false, alt: false, shift: false, meta: false, repeat: false },
        down: true,
    };
    overlay::on_key(&mut slot, &esc);
    assert!(!slot.is_open(), "Escape dismisses");
}
