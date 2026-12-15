#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX67-1 LIVE-LOOP gate — every text field on the Dashboard Control MESSAGES page must take typed
//! text from the console's OWN on-screen keyboard (`#osk`), and the field's submit must post the
//! body 1.5.26's `oskSetSubmit` handler posts.
//!
//! Before FX67 the page had no keyboard at all: `msg:focus:<n>` set a `focus` index nobody painted,
//! and the caps (`osk:key:*`) only existed on the Settings page, so typing into any Messages field
//! was impossible on the device.
//!
//! The gate drives `kiosk::run` with a FakeHost (the frame loop, the real hit table, the real press
//! router) — the coordinates for each press are read back off the SAME painter the loop uses, then
//! the run replays them. 1.5.26 anchors: `oskInput` + `showOSKFor` (`control-content-osk.js:90-100`),
//! `oskSetSubmit` (`shared-osk.js:70-81,207`), the editor submits
//! (`control-content-osk.js:174-175`, `control-message-schedules.js:139`,
//! `control-special-feeds.js:60,100,239`).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use serde_json::Value;
use tiny_skia::Pixmap;

const VP_W: usize = 1920;
const VP_H: usize = 1080;
/// A pinned wall clock (midday, 2026-06-08T17:33Z) so night dim / the day rollover cannot change
/// what the loop paints (`control_osk_loop.rs`'s own finding).
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: usize,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(200));
                if limit != u64::MAX {
                    self.t = limit;
                }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {
        self.snaps += 1;
    }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

/// The captured dashboard's `span.moon[0]>svg[0]` box → (92, 1018.5) (`control_live_loop.rs`).
const MOON: (f64, f64) = (92.0, 1018.5);

fn scene_path() -> String {
    format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))
}

/// The control server the Messages page reads: every card's first-open read plus the writes the
/// editors post. Every request is recorded as `"METHOD PATH BODY"`.
fn stub() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            let head = loop {
                let Ok(n) = c.read(&mut buf) else { break String::new() };
                if n == 0 {
                    break String::new();
                }
                raw.extend_from_slice(&buf[..n]);
                if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break String::from_utf8_lossy(&raw[..p]).to_string();
                }
            };
            if head.is_empty() {
                continue;
            }
            let body = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|p| String::from_utf8_lossy(&raw[p + 4..]).to_string()).unwrap_or_default();
            let mut it = head.lines().next().unwrap_or("").split(' ');
            let method = it.next().unwrap_or("").to_string();
            let path = it.next().unwrap_or("").to_string();
            log.lock().unwrap().push(format!("{method} {path} {body}"));
            let answer = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#,
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#,
                "/api/compliments" => r#"{"messages":[{"id":1,"text":"Water the seedlings.","origin":"custom","weight":1}],"removedDefaults":[],"defaultsCleared":false}"#,
                "/api/temporary-messages" => r#"{"items":[]}"#,
                "/api/scheduled-messages" => r#"{"items":[]}"#,
                "/api/birthdays" => r#"{"items":[]}"#,
                "/api/celebrations" => r#"{"items":[]}"#,
                "/api/message-sources" => r#"{"defs":[],"prefs":{"enabled":[]},"cache":{"items":[{"id":7,"text":"A pulled fact.","source":"quotes","weight":1}]}}"#,
                _ => "{}",
            }
            .to_string();
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", answer.len(), answer);
            let _ = c.write_all(resp.as_bytes());
        }
    });
    (port, seen)
}

/// One walk of the console's OWN hit table: the rect each step lands on (a `wheel:<n>` step is a
/// notch, which has no rect) and the final build's table, so a caller can read a field's box or the
/// console's state after the same sequence the loop will replay.
struct Walk {
    boxes: Vec<[f64; 4]>,
    hits: Vec<(String, [f64; 4])>,
    search: String,
}

fn walk(port: u16, steps: &[String]) -> Walk {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(port), (VP_W as f64, VP_H as f64), "full", Fresh::default(), T0_EPOCH_MS, &mut rp)
        .expect("the console mounts");
    let mut boxes = Vec::new();
    for (i, tag) in steps.iter().enumerate() {
        if let Some(n) = tag.strip_prefix("wheel:") {
            for _ in 0..n.parse::<usize>().unwrap_or(0) {
                s.wheel_control(false, &mut rp);
            }
            boxes.push([0.0; 4]);
            continue;
        }
        let r = s
            .control_build
            .as_ref()
            .expect("painted")
            .hits
            .iter()
            .find(|h| &h.tag == tag)
            .unwrap_or_else(|| panic!("no `{tag}` hit at step {i}"))
            .rect;
        boxes.push(r);
        s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, T0_EPOCH_MS, &mut rp);
    }
    let hits = s.control_build.as_ref().expect("painted").hits.iter().map(|h| (h.tag.clone(), h.rect)).collect();
    let search = s.control.as_ref().and_then(|c| c.content.as_ref()).map(|c| c.search.value().to_string()).unwrap_or_default();
    Walk { boxes, hits, search }
}

/// One field's end-to-end case: the presses that open the card + editor, then each field to focus
/// with the caps typed into it, and what the submit must put on the wire.
struct Case {
    /// `tab:content` plus the card/editor presses.
    open: Vec<&'static str>,
    /// `(field tag, caps)` in press order — the submit runs after the LAST field's caps, the way a
    /// household fills the form top to bottom.
    fields: Vec<(&'static str, Vec<&'static str>)>,
    /// `(path, [(json key, expected text)])`.
    post: (&'static str, Vec<(&'static str, &'static str)>),
}

/// `(stub log, host, the walk, the virtual ms of the LAST focus press, the ms its caps landed)`.
fn run_case(c: &Case) -> (Vec<String>, FakeHost, Walk, (u64, u64)) {
    let (port, seen) = stub();
    let mut steps: Vec<String> = c.open.iter().map(|s| s.to_string()).collect();
    for (field, caps) in c.fields.iter() {
        steps.push(field.to_string());
        for cap in caps {
            steps.push(format!("osk:key:{cap}"));
        }
    }
    steps.push("osk:key:submit".to_string());
    let w = walk(port, &steps);
    // The focus press of the LAST field and the frame at which its caps are done.
    let last = c.fields.len() - 1;
    let focus_step = c.open.len() + c.fields[..last].iter().map(|(_, caps)| caps.len() + 1).sum::<usize>();
    let focused_at = 900 + 300 * focus_step as u64;
    let typed_at = focused_at + 300 + 200 * c.fields[last].1.len() as u64;
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    for i in 0..3u64 {
        press(&mut q, 100 + i * 180, MOON.0, MOON.1);
    }
    let mut t = 900;
    for (i, step) in steps.iter().enumerate() {
        if step.starts_with("wheel:") {
            q.push((t, InputEvent::Wheel { x: 960.0, y: 600.0, up: false }));
        } else {
            let r = w.boxes[i];
            press(&mut q, t, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        }
        t += 300;
    }
    // The probe rect is the field's POST-focus box: `showOSKFor` centre-scrolls the page, so the
    // unfocused rect is no longer where the field is painted once the caps are typed.
    let mut h = FakeHost { t: 0, queue: q, snaps: 0 };
    let mut src = StaticScene::load(&scene_path()).expect("captured dashboard scene");
    // Long enough to carry every press: the FakeHost jumps virtual time to the next event, and a run
    // that ended early would silently drop the tail of the script.
    let opts = RunOpts { port: Some(port), seconds: Some(30_000), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);
    assert!(h.t >= typed_at, "the run carried the whole script (t={} typed_at={typed_at})", h.t);
    (seen.lock().unwrap().clone(), h, w, (focused_at, typed_at))
}

/// The one write the case's submit owes.
fn assert_post(seen: &[String], path: &str, want: &[(&str, &str)]) {
    let hit = seen.iter().find(|r| r.starts_with(&format!("POST {path} "))).unwrap_or_else(|| {
        let got: Vec<&str> = seen.iter().filter_map(|r| r.split(' ').nth(1)).collect();
        panic!("no `POST {path}` on the wire; the stub saw {got:?}")
    });
    let body: Value = serde_json::from_str(hit.splitn(3, ' ').nth(2).unwrap_or("{}")).expect("the POST body is JSON");
    for (k, v) in want {
        let got = match body.get(*k) {
            Some(Value::String(s)) => s.clone(),
            Some(o) => o.to_string(),
            None => panic!("`{path}` body has no `{k}`: {body}"),
        };
        assert_eq!(&got, v, "`{path}` body.{k} (whole body: {body})");
    }
}

/// Cards 0/1/2/3/4/6 in the Messages page: a field in each is focused with the painted keyboard's
/// own caps, and the submit posts the body 1.5.26's `oskSetSubmit` handler posts.
#[test]
fn every_messages_field_takes_typed_text_and_its_submit_posts_the_body() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let cases: Vec<Case> = vec![
        // `editor(null)`'s first field: `oskSetSubmit(f1, "Add", () => saveMessage.click())`.
        Case { open: vec!["tab:content", "sec:content:0", "msg:add"], fields: vec![("msg:focus:0", vec!["z", "e", "b", "r", "a"])],
               post: ("/api/compliments/add", vec![("text", "Zebra"), ("origin", "custom"), ("weight", "1")]) },
        // …and its optional date: an `mmdd` `oskInput`, digits only with the dashes inserted.
        Case { open: vec!["tab:content", "sec:content:0", "msg:add"],
               fields: vec![("msg:focus:0", vec!["f", "a", "i", "r"]), ("msg:focus:1", vec!["1", "2", "2", "5"])],
               post: ("/api/compliments/add", vec![("text", "Fair"), ("date", "12-25")]) },
        // `renderCtrlTempMessages`: `oskSetSubmit(text,"Add", () => addTemporary.click())`.
        Case { open: vec!["tab:content", "sec:content:1"], fields: vec![("msg:focus:0", vec!["q", "a", "t"])],
               post: ("/api/temporary-messages/add", vec![("text", "Qat"), ("expires", "120m"), ("weight", "500")]) },
        // `renderCtrlScheduledMessages`: all five fields bind the same save, and each one's own mode
        // formats what is typed into it (text / `date` / `time`).
        // The start-time field is PREFILLED (`08:00`), and an `oskMode` field formats the digits it
        // holds — so it takes the keyboard's ⌫ before new digits reach it, exactly as the reference
        // behaves (`_oskSetValue` slices the digit run, `shared-osk.js:20-30`).
        Case { open: vec!["tab:content", "sec:content:2", "msg:sched-add"],
               fields: vec![("msg:focus:0", vec!["h", "i"]), ("msg:focus:2", vec!["\u{232b}", "\u{232b}", "\u{232b}", "\u{232b}", "\u{232b}", "0", "6", "3", "0"])],
               post: ("/api/scheduled-messages/add", vec![("text", "Hi"), ("startTime", "06:30")]) },
        // `renderCtrlBirthdays`: the name and the `mmdd` birthday.
        Case { open: vec!["tab:content", "sec:content:3", "msg:bday-add"],
               fields: vec![("msg:focus:0", vec!["a", "n", "n"]), ("msg:focus:1", vec!["0", "7", "0", "4"])],
               post: ("/api/birthdays/add", vec![("name", "Ann"), ("date", "07-04")]) },
        // `renderCtrlCelebrations`.
        Case { open: vec!["tab:content", "sec:content:4", "msg:celeb-add"],
               fields: vec![("msg:focus:0", vec!["g", "a", "l", "a"]), ("msg:focus:1", vec!["0", "1", "0", "1"])],
               post: ("/api/celebrations/add", vec![("label", "Gala"), ("date", "01-01")]) },
        // `editFeedItem`: `oskSetSubmit(text,"Save", () => savePulled.click())`.
        // The feeds card's rows sit below the fold at 1920x1080 (the `controlfeeds` capture pins
        // `#ctrlpage-content` at 520), so the page takes three notches before its row is reachable.
        Case { open: vec!["tab:content", "sec:content:6", "wheel:1", "wheel:1", "wheel:1", "msg:feed-edit:7"],
               // `editFeedItem(it)` seeds the field with the row's own text and the caret sits at its
               // end, so the caps append (`oskInput("feed item text", it.text)`, `:233`).
               fields: vec![("msg:focus:0", vec!["n", "e", "w"])],
               post: ("/api/message-sources/item/update", vec![("text", "A pulled fact.New"), ("id", "7")]) },
    ];
    for c in cases.iter() {
        let (seen, _h, _w, _t) = run_case(c);
        assert_post(&seen, c.post.0, &c.post.1);
    }
}

/// The personal-messages search field is an `oskInput` too, but `oskSetSubmit(search,"Done",
/// () => drawList())` binds no write: the keyboard must paint, its caps must type into the field, and
/// the submit must post nothing at all.
#[test]
fn the_search_field_types_through_the_loop_and_its_done_posts_nothing() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let c = Case { open: vec!["tab:content", "sec:content:0"], fields: vec![("msg:search", vec!["w", "a", "t"])], post: ("", Vec::new()) };
    let (seen, h, w, _t) = run_case(&c);
    let posts: Vec<&str> = seen.iter().filter(|r| r.starts_with("POST ")).filter_map(|r| r.split(' ').nth(1)).collect();
    assert!(posts.is_empty() || posts.iter().all(|p| *p == "/api/compliments/reconcile-defaults"), "Done posts no write: {posts:?}");
    assert!(h.snaps > 0, "the loop presented frames");
    // The keyboard the loop painted is in the SAME build the caps were read off: its panel, its
    // `Done` cap and the field's own live value. (Read before the submit: `oskSubmit` hides the
    // panel, so the post-submit build carries none of it.)
    let (port, _seen) = stub();
    let mut pre: Vec<String> = vec!["tab:content".into(), "sec:content:0".into(), "msg:search".into()];
    pre.extend(["w", "a", "t"].iter().map(|c| format!("osk:key:{c}")));
    let up = walk(port, &pre);
    assert!(up.hits.iter().any(|(t, _)| t == "osk:panel"), "the keyboard panel is painted");
    assert!(up.hits.iter().any(|(t, _)| t == "osk:key:submit"), "the `Done` cap is tappable");
    assert_eq!(up.search, "Wat", "the caps typed into the search field's own state");
    // `showOSKFor` latches the one-shot shift, so the typed term is capitalised.
    assert_eq!(w.search, "Wat", "the caps typed into the search field's own state");
}
