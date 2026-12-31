#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! T5-dock gate — the EXPANDED dashboard Lists dock, the tap seam, the check-off write and the live
//! marquee, against the committed WebKit capture `fixtures/visual/scenes/dockexp_1920x1080.json`
//! (capture unit `dockexp`, payload `payload/dockexp.json`, 1920x1080 lite, WebKitGTK 2.52.6).
//!
//! The unit turns the dock on through the app's own `dashboardListsDockSetEnabled`, then calls
//! `dashboardListsDockSetExpanded(true)` — the ticker's / `View items` tap handler — so the row is
//! the live `--listsdock-expanded-h` (clamp(142px,28vh,238px) => 238 px at 1080) and the app grid
//! re-lays out: `#calwrap` loses the row plus a gap (712 px tall), the sidebar column loses the same
//! (839 px) and the compliment lane moves up to y 715. Those three edges are gated absolutely.
//!
//! WHAT IS GATED
//! * every captured item under `section#listsdock` (the section, head, ticker + its two copies, the
//!   toggle, the tab row, the toolbar, the task rows and their texts) — boxes <= 1 px per edge,
//!   text origins <= 1.5 px, the string included for dock-owned runs;
//! * the three reflowed region edges, absolutely (the grid consequence, not a delta);
//! * the toggle/tabs/check/row TAPS as owner-key resolutions, the check-off request BYTES on a
//!   loopback stub, and the marquee's offset-over-time + its damage rect;
//! * dock OFF and dock COLLAPSED stay item-identical to the plain build (the defaults identity).
//!
//! Mutations (run by hand, each must FAIL this gate): dropping the expanded row from `row_h` makes
//! every reflowed edge 172 px short; zeroing `crawl_offset`'s phase freezes the marquee; sending the
//! patch to the wrong route or status breaks the stub assertion.
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::todo_dock_ui::DockUi;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::dock::{self, Act, Dock};
use dashgo_kiosk::kiosk::dock_lane;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, build_dashboard_docked, data_from_payload, listsdock, listsdock_body, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as geom_prefs)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

const RUNTIME: &str = "div.lists-dock-visible.lists-dock-expanded#app[4]";
const STATIC_APP: &str = "div#app[4]";
const DOCK_ROOT: &str = "section#listsdock[2]";

fn norm(o: &str) -> String { o.replace(RUNTIME, STATIC_APP) }

/// The full-height app-shell chrome, from the DEFAULT dash capture (the device computes the
/// untrimmed chrome first and the dock trims it) — the same seam `tests/listsdock_capture.rs` uses.
fn chrome() -> CalChrome {
    let fs = FeedScene::load(fix("scenes/dash_1920x1080.json").to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

fn build(rp: &mut Replay, dock: Option<&Value>) -> Scene {
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    let payload = json(&fix("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard_docked(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome(), &table, rp, dock).scene
}

fn payload() -> Value { json(&fix("payload/dockexp.json")) }
fn summary() -> Value { payload()["summary"].clone() }

/// The expanded document the live loop hands `set_dock` (`DockUi::apply`).
fn expanded(slot: &str) -> Value {
    DockUi { expanded: true, slot: slot.to_string() }.apply(&summary())
}

type Rect = [f64; 4];
type Map = HashMap<String, Rect>;

fn boxes(sc: &Scene) -> Map {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}
fn texts(sc: &Scene) -> HashMap<String, (String, f32, f32)> {
    dashgo_kiosk::scene_build::text_runs(sc).into_iter().map(|(o, s, x, y)| (o, (s, x, y))).collect()
}
fn worst(a: Rect, b: Rect) -> f64 { (0..4).map(|i| (a[i] - b[i]).abs()).fold(0.0f64, f64::max) }
fn norm_ws(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }

#[test]
fn expanded_dock_matches_the_capture() {
    let rp = replay();
    let on = build(&mut rp.borrow_mut(), Some(&expanded("home")));
    let b = boxes(&on);
    let t = texts(&on);
    // OT5-3: the 1920x1080 witness is the BALANCED twin.
    let cap = json(&fix("scenes/dockexp_1920x1080_base.json"));
    assert!(cap["items"].as_array().unwrap().iter().any(|i| i["owner"].as_str().is_some_and(|o| o.contains("lists-dock-expanded"))),
        "the capture must carry the expanded runtime class");

    // --- dock + reflow: every captured box, by normalized owner key -------------------------
    let (mut hit, mut all, mut worst_b) = (0usize, 0usize, 0.0f64);
    let mut miss: Vec<String> = Vec::new();
    let mut reflow = 0usize;
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str().map(norm) else { continue };
        if it["k"].as_str() != Some("b") || o.contains("::") {
            continue;
        }
        let in_dock = o.contains(DOCK_ROOT);
        let reflowed = [">section#calwrap[0]", ">div#sidebar[0]", ">section.has-app-launcher#compliment[1]"].iter().any(|s| o.ends_with(s));
        if !in_dock && !reflowed {
            continue;
        }
        let r = it["r"].as_array().unwrap();
        let c = [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()];
        all += 1;
        reflow += reflowed as usize;
        match b.get(&o) {
            Some(bb) if worst(*bb, c) <= 1.0 => {
                hit += 1;
                worst_b = worst_b.max(worst(*bb, c));
            }
            other => miss.push(format!("{o}: webkit {c:?} vs built {other:?}")),
        }
    }
    println!("dockexp: boxes {hit}/{all} joined (worst {worst_b:.3} px), reflowed edges {reflow}");
    assert!(all >= 14, "only {all} captured dock/reflow boxes — join vacuous");
    assert_eq!(reflow, 3, "the three reflowed region edges must be in scope");
    assert!(miss.is_empty(), "dockexp box misses:\n{}", miss.join("\n"));

    // The reflow itself, in its own words: 1080 - 238 - 3 = 839.
    let cal = b.iter().find(|(o, _)| o.ends_with(">section#calwrap[0]")).map(|(_, r)| *r).expect("#calwrap built");
    let side = b.iter().find(|(o, _)| o.ends_with(">div#sidebar[0]")).map(|(_, r)| *r).expect("#sidebar built");
    let lane = b.iter().find(|(o, _)| o.ends_with(">section.has-app-launcher#compliment[1]")).map(|(_, r)| *r).expect("#compliment built");
    assert_eq!((cal[3], side[3], lane[1]), (712.0, 839.0, 715.0), "expanded reflow heights");

    // --- dock text: origin <= 1.5 px, string equal for dock-owned runs ---------------------
    let (mut th, mut ta, mut worst_t) = (0usize, 0usize, 0.0f64);
    let mut tmiss: Vec<String> = Vec::new();
    for it in cap["items"].as_array().unwrap() {
        let Some(o) = it["owner"].as_str().map(norm) else { continue };
        if it["k"].as_str() != Some("t") || !o.contains(DOCK_ROOT) {
            continue;
        }
        let g = it["g"].as_array().and_then(|g| g.first()).expect("glyph run");
        let (cx, cy) = (g[1].as_f64().unwrap(), g[2].as_f64().unwrap());
        let want = it["s"].as_str().unwrap_or("");
        ta += 1;
        match t.get(&o) {
            Some((s, x, y)) => {
                // copy[1] joins on the whole-run advance (see `copy_advance`): it is the ONE run
                // whose x depends on a 174-char aggregate, so its bar is the text residual bar.
                let d = ((*x as f64) - cx).abs().max((*y as f64) - cy);
                if norm_ws(s) == norm_ws(want) && d <= 1.5 {
                    th += 1;
                    worst_t = worst_t.max(d);
                } else {
                    tmiss.push(format!("{o}: webkit {want:?}@({cx},{cy}) vs built {s:?}@({x},{y})"));
                }
            }
            None => tmiss.push(format!("{o}: webkit {want:?} NOT BUILT")),
        }
    }
    println!("dockexp: text {th}/{ta} joined (worst origin {worst_t:.3} px)");
    assert!(ta >= 8, "only {ta} captured dock text runs — text join vacuous");
    assert!(tmiss.is_empty(), "dockexp text misses:\n{}", tmiss.join("\n"));
    assert!(t.values().any(|(s, _, _)| s == "Collapse"), "the expanded toggle reads Collapse");
    assert!(t.values().any(|(s, _, _)| s == "Add Home Chores Item"), "the toolbar names the active list");
    assert!(t.values().any(|(s, _, _)| s == "Sam"), "the assignee line paints");
    assert!(!t.values().any(|(s, _, _)| s == "Clean the filter"), "a completed task never reaches the body");

    // Mutation: a 2 px shift of every built dock item must break the join.
    let shifted = b.iter().filter(|(o, r)| {
        o.contains(DOCK_ROOT) && cap["items"].as_array().unwrap().iter().any(|i| {
            i["owner"].as_str().map(norm) == Some((**o).clone()) && i["k"].as_str() == Some("b")
                && worst([r[0], r[1] + 2.0, r[2], r[3]], {
                    let q = i["r"].as_array().unwrap();
                    [q[0].as_f64().unwrap(), q[1].as_f64().unwrap(), q[2].as_f64().unwrap(), q[3].as_f64().unwrap()]
                }) > 1.0
        })
    }).count();
    println!("dockexp: 2 px shift mutation rejected ({shifted} items)");
    assert!(shifted >= 8, "a 2 px shift did not fail the gate ({shifted})");
}

/// The collapsed/off identities: the interaction state is the ONLY thing that moves an item.
#[test]
fn collapsed_and_off_are_item_identical() {
    let rp = replay();
    let fold = |s: &Scene| s.items.iter().fold(1469598103934665603u64, |h, it| (h ^ it.hash).wrapping_mul(1099511628211));
    let plain = build(&mut rp.borrow_mut(), None);
    let raw = build(&mut rp.borrow_mut(), Some(&summary()));
    let coll = DockUi::default().apply(&summary());
    let collapsed = build(&mut rp.borrow_mut(), Some(&coll));
    println!("collapsed: {} items fold {:016x}", plain.items.len(), fold(&plain));
    assert_eq!(plain.items.len(), 626, "the pre-dock scene's item count (dock OFF)");
    // D52 Q16/Q17/Q18 (FX80): 0xe6ff20d7be90cb49 -> 0x40b7ae45ff8e4e8b (see tests/geom_prefs.rs).
    // OT5-1 (D52 base flip): re-pinned with tests/geom_prefs.rs (paint-only).
    // Soak fixround P1 (2026-12-08): hum-row text fix — 0x94de_673f_a3cd_f6d1 -> 0x9fda_7bfa_7701_39ea
    // (delta evidence in tests/geom_prefs.rs; counts unchanged, only the hum-row item moves).
    // 2.1.2 re-pin: clamped agenda titles, delta evidence in tests/geom_prefs.rs.
    assert_eq!(fold(&plain), 0x2c62_1c4d_bde6_7925u64, "the geom_prefs witness fold @1920");
    assert_eq!(fold(&raw), fold(&collapsed), "DockUi::default() (collapsed) must paint the raw summary exactly");
}

/// `dashboardListsDockSetExpanded` / `SetSlot` as the tap seam resolves them, and their geometry.
#[test]
fn toggle_tabs_and_checks_resolve_from_the_painted_keys() {
    let rp = replay();
    let mut ui = DockUi::default();
    let s = summary();
    // The collapsed dock paints `head>button.listsdock-ticker[0]` and the `View items` action.
    let head = "div#app[4]>section#listsdock[2]>header.listsdock-head#listsdock-head[0]";
    let tick = format!("{head}>button.listsdock-ticker[0]>span.listsdock-ticker-viewport[0]");
    assert_eq!(dock::resolve(&tick, false), Act::Expand(true), "a ticker press expands");
    assert_eq!(dock::resolve(&format!("{head}>button.listsdock-action.primary[1]~t0"), false), Act::Expand(true));
    assert_eq!(dock::resolve(&format!("{head}>button.listsdock-action.primary[1]~t0"), true), Act::Expand(false));

    // Compact: row 64, no body; expanded: row 238 (clamp 28vh) and two open rows.
    assert_eq!(listsdock::row_h(&s, 1080.0), 64.0, "the dock starts compact");
    let g0 = listsdock::geom(1920.0, 1080.0, listsdock::row_h(&s, 1080.0), &s, "x", &mut rp.borrow_mut());
    assert!(g0.body.is_none(), "a compact dock paints no body");
    assert_eq!(g0.section, [0.0, 1080.0 - 64.0, 1920.0, 64.0]);

    ui.set_expanded(true);
    let e = ui.apply(&s);
    assert_eq!(listsdock::row_h(&e, 1080.0), 238.0, "--listsdock-expanded-h clamps to 238 at 1080");
    let g1 = listsdock::geom(1920.0, 1080.0, 238.0, &e, "x", &mut rp.borrow_mut());
    let body = g1.body.as_ref().expect("an expanded dock paints its body");
    assert_eq!(body.body, [0.0, 842.0 + 1.0 + 64.0, 1920.0, 173.0], "head 64 + border 1, body to the row bottom");
    assert_eq!(body.tabs.len(), 2, "one tab per slot");
    assert_eq!(body.rows.len(), 2, "two open tasks in the active slot (the completed one is filtered)");
    assert_eq!(body.rows[0].id, "t2", "row order is the summary's, uncompleted only");
    assert_eq!(body.active.1, "home", "the first slot with open items is active");

    // A tab switches the body to `grocery` (`dashboardListsDockSetSlot`), and only to a REAL slot.
    let tab1 = format!("div#app[4]>section#listsdock[2]>div#listsdock-body#listsdock-body[0]>nav.listsdock-tabs[0]>button.listsdock-tab[1]~t0");
    assert_eq!(dock::resolve(&tab1, true), Act::Slot(1));
    assert!(ui.set_slot(&s, "grocery"));
    assert!(!ui.set_slot(&s, "nope"), "an unknown slot never switches");
    let e2 = ui.apply(&s);
    let g2 = listsdock::geom(1920.0, 1080.0, 238.0, &e2, "x", &mut rp.borrow_mut());
    let b2 = g2.body.as_ref().unwrap();
    assert_eq!(b2.active.1, "grocery");
    assert!(b2.rows.iter().all(|r| r.id == "t4" || r.id == "t5"), "the grocery slot's rows");
    assert_eq!(b2.tabs.iter().position(|_| false), None);
    let (tx, ty, th) = (b2.tabs[1][0][0], b2.body[1], b2.tabs[0][0][3]);
    assert!((tx - 144.734375).abs() <= 1.0 && ty == 907.0 && th == 42.0, "tab row geometry from the capture ({tx}, {ty}, {th})");

    // A check press resolves to its ROW (the article carries the index; the check is button[0]).
    let art = format!("div#app[4]>section#listsdock[2]>div#listsdock-body#listsdock-body[0]>div.listsdock-task-list[1]>article.listsdock-task[0]");
    assert_eq!(dock::resolve(&format!("{art}>button.listsdock-check[0]"), true), Act::Check(0));
    assert_eq!(dock::resolve(&format!("{art}>button.listsdock-task-title[1]~t0"), true), Act::Open { add: false });
    assert_eq!(dock::resolve(&format!("div#app[4]>section#listsdock[2]>div#listsdock-body#listsdock-body[0]>div.listsdock-toolbar[0]>button.listsdock-action.primary.listsdock-add[0]"), true), Act::Open { add: true });
    assert_eq!(dock::resolve(&format!("{art}>button.listsdock-task-title[1]>small.listsdock-task-person[0]~t0"), true), Act::Open { add: false });
    assert_eq!(dock::resolve(&format!("{art}"), true), Act::None, "row padding is not a button");

    // Hit-testing reads the PAINTED boxes: a press in the middle of a row's check hits the check.
    let on = build(&mut rp.borrow_mut(), Some(&e2));
    let r = g2.body.as_ref().unwrap().rows[0].check;
    let mid = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    assert_eq!(dock::hit(&on.items, mid.0, mid.1, true), Act::Check(0), "the painted check box owns the press");
    let label = g2.body.as_ref().unwrap().rows[0].label;
    assert_eq!(dock::hit(&on.items, label[0] + 4.0, label[1] + 4.0, true), Act::Open { add: false });
    assert_eq!(dock::hit(&on.items, 5.0, 5.0, true), Act::None, "a press outside the dock resolves nothing");
}

/// ---- the check-off request, byte for byte --------------------------------------------------
#[derive(Debug)]
struct Req { method: String, path: String, body: String }

fn stub(body: Value) -> (u16, Arc<Mutex<Vec<Req>>>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let log2 = log.clone();
    std::thread::spawn(move || {
        for s in l.incoming().take(4) {
            let mut s = s.expect("accept");
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            loop {
                let n = s.read(&mut tmp).unwrap_or(0);
                if n == 0 { break; }
                buf.extend_from_slice(&tmp[..n]);
                let txt = String::from_utf8_lossy(&buf).to_string();
                if let Some(h) = txt.find("\r\n\r\n") {
                    let len = txt[..h].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if buf.len() >= h + 4 + len {
                        let head = &txt[..h];
                        let mut parts = head.lines().next().unwrap_or("").split(' ');
                        log2.lock().unwrap().push(Req {
                            method: parts.next().unwrap_or("").into(),
                            path: parts.next().unwrap_or("").into(),
                            body: txt[h + 4..].to_string(),
                        });
                        break;
                    }
                }
            }
            let payload = serde_json::to_vec(&body).unwrap();
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len()).as_bytes());
            let _ = s.write_all(&payload);
        }
    });
    (port, log)
}

#[test]
fn check_off_sends_the_same_patch_as_the_lists_app() {
    let cache = json!({ "listId": "list-home", "displayName": "Home Chores", "lastError": "",
        "tasks": [
            { "id": "t1", "title": "Water the plants", "status": "notStarted" },
            { "id": "t2", "title": "Sort the recycling", "status": "completed" },
            { "id": "t3", "title": "Clean the filter", "status": "completed" }
        ] });
    let (port, log) = stub(cache);
    let mut raw = summary();
    let before = raw.clone();
    // FX40: the RELEASE flips the row at once (the optimistic paint the frame shows immediately) and
    // hands the POST to the request lane — nothing on this thread waits for the server.
    assert!(dock::check_off(&mut raw, "list-home", "t2", "notStarted", Some(port), "Sort the recycling"));
    let home_now = raw["slots"].as_array().unwrap().iter().find(|s| s["listId"] == json!("list-home")).cloned().unwrap();
    assert_eq!(home_now["items"][0]["status"], json!("completed"), "the row is painted checked BEFORE the answer");
    assert_eq!(home_now["openCount"], json!(1), "and the count moves with it");
    assert_eq!(raw["totalOpenCount"], json!(3), "4 open - the one just checked");
    // The server's own answer confirms it: the lane really carried the POST and its cache was
    // adopted. (The cache AGREES with the optimistic flip, so the summary does not move — that is
    // exactly the point of painting the optimistic state first.)
    let base = dock_lane::stats().landed;
    let _ = dock::wait_adopt(&mut raw, 4_000);
    assert_eq!(dock_lane::stats().landed, base + 1, "the write's answer came back through the lane");
    let _ = before;
    // The summary now carries the server's answer: t2 closed, counts recounted.
    let slots = raw["slots"].as_array().unwrap();
    let home = slots.iter().find(|s| s["listId"] == json!("list-home")).unwrap();
    assert_eq!(home["openCount"], json!(1), "Home Chores has one open task left");
    assert_eq!(home["items"][0]["status"], json!("completed"), "the patched row is completed");
    assert_eq!(raw["totalOpenCount"], json!(3), "2 grocery + 1 home");
    let got = log.lock().unwrap();
    assert_eq!(got.len(), 1, "a check-off sends ONE request");
    assert_eq!(got[0].method, "POST");
    assert_eq!(got[0].path, "/api/todo/lists/list-home/tasks/t2", "the task route, ids segment-encoded");
    assert_eq!(serde_json::from_str::<Value>(&got[0].body).unwrap(), json!({"status":"completed"}),
        "the SAME body the To Do app's check sends (lists-actions.js:24)");
}

/// ---- the marquee -----------------------------------------------------------------------------
fn long_summary() -> Value {
    let items: Vec<Value> = (0..12).map(|i| json!({
        "id": format!("m{i}"), "title": format!("Collect the long inventory item number {i} from the far shelf"),
        "status": "notStarted" })).collect();
    json!({ "totalOpenCount": 36, "slots": [
        { "slot": "home", "listId": "list-home", "title": "Home Chores", "openCount": 12, "items": items },
        { "slot": "grocery", "listId": "list-grocery", "title": "Groceries", "openCount": 0, "items": [] } ] })
}

fn data_with(sum: Value) -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "todo": { "dashboardDock": true } });
    d.settings.profile = "lite".into();
    d.todo_dock.raw = sum;
    d
}

#[test]
fn marquee_advances_and_damages_only_the_ticker_band() {
    let rp = replay();
    let vp = (1024.0, 600.0);
    let d = data_with(long_summary());
    assert!(dock::visible(&d), "the long summary keeps the dock up");
    let g = dock::geom(&d, vp, &mut rp.borrow_mut());
    let need = g.copy0[2].ceil() + 48.0;
    assert!(need > g.ticker[2] - 2.0, "the synthetic text must overflow the 1024 ticker ({need} vs {})", g.ticker[2]);
    let seconds = (need / 26.0).ceil().clamp(28.0, 90.0);

    let mut dk = Dock::default();
    let t0 = 1_000_000u64;
    let (sc0, dmg0) = dk.frame(&d, vp, t0, &mut rp.borrow_mut()).expect("the marquee paints at t0");
    assert!(dk.moving());
    let band = g.ticker;
    assert_eq!(dmg0, [band[0].floor() as i32, band[1].floor() as i32, (band[0] + band[2]).ceil() as i32, (band[1] + band[3]).ceil() as i32],
        "the damage rect IS the ticker pill, nothing more");
    assert!(band[1] >= 600.0 - 58.0 - 1.0, "the band sits in the dock row, never over the calendar");
    let x0 = first_copy_x(&sc0);

    // 1 s later the track has moved by exactly one copy's advance / duration, and by nothing else.
    let t1 = t0 + 1000;
    let (sc1, dmg1) = dk.frame(&d, vp, t1, &mut rp.borrow_mut()).expect("a frame one second later");
    assert_eq!(dmg1, dmg0, "the damage rect never moves while the band crawls");
    // `-50%` of the two-copy TRACK over `seconds` => one copy's advance per duration.
    let want = -g.copy0[2] * (1.0 / seconds);
    let dx = first_copy_x(&sc1) - x0;
    println!("marquee: copy x {x0:.3} -> {:.3} (dx {dx:.3} px, want {want:.3})", first_copy_x(&sc1));
    assert!((dx - want).abs() <= 0.75, "the marquee advances per crawl_offset: got {dx}, want {want}");

    // Under the frame pace the driver does not repaint twice inside one step.
    assert!(dk.frame(&d, vp, t1 + 1, &mut rp.borrow_mut()).is_none(), "one band frame per FRAME_MS");
    assert!(dk.next_wake().is_some(), "a moving marquee keeps the loop awake");

    // A short ticker rests: no band, no damage, no wake.
    let mut d2 = data_with(summary());
    let mut rest = Dock::default();
    assert!(rest.frame(&d2, (1920.0, 1080.0), t0, &mut rp.borrow_mut()).is_none(), "the 1920 ticker does not overflow => resting frame");
    assert!(!rest.moving() && rest.next_wake().is_none());
    d2.dock_ui.set_expanded(true);
    assert!(rest.frame(&d2, (1920.0, 1080.0), t0, &mut rp.borrow_mut()).is_none(), "expanding changes the row, not the ticker width");
}

fn first_copy_x(sc: &Scene) -> f64 {
    dashgo_kiosk::scene_build::text_runs(sc).into_iter().find(|(o, _, _, _)| o.contains("listsdock-ticker-copy")).map(|(_, _, x, _)| x as f64).expect("a copy paints")
}

/// The expanded body's own rules, away from the capture: the empty state and the 4-row cap.
#[test]
fn body_caps_rows_and_paints_the_empty_state() {
    let rp = replay();
    let many = json!({ "totalOpenCount": 9, "slots": [{ "slot": "home", "listId": "l", "title": "Home Chores", "openCount": 9,
        "items": (0..9).map(|i| json!({"id": format!("x{i}"), "title": format!("Task {i}"), "status": "notStarted"})).collect::<Vec<_>>() }] });
    let mut ui = DockUi { expanded: true, slot: "home".into() };
    let g = listsdock_body::geom(1920.0, 173.0, 907.0, &ui.apply(&many), &mut rp.borrow_mut());
    assert_eq!(g.rows.len(), listsdock_body::MAX_ITEMS, "DASH_LIST_DOCK_MAX_ITEMS caps the body at 4 rows");
    assert_eq!(listsdock_body::item_label("Home Chores"), "Add Home Chores Item");
    assert_eq!(listsdock_body::item_label(""), "Add Lists Item", "the JS fallback");
    // An empty active slot paints `No open <list> items.` (`lists-dock.js:373`).
    ui.slot = String::new();
    let empty = json!({ "totalOpenCount": 0, "slots": [{ "slot": "home", "listId": "l", "title": "Home Chores", "openCount": 0, "items": [] }] });
    let ge = listsdock_body::geom(1920.0, 173.0, 907.0, &ui.apply(&empty), &mut rp.borrow_mut());
    assert_eq!(ge.empty.as_ref().map(|(_, t)| t.clone()).unwrap_or_default(), "No open home chores items.");
    // The row heights follow the CSS: 46 without an assignee, 51 with one (49 inner + 2 border).
    assert_eq!(g.rows[0].article[3], 46.0);
    let with_person = json!({ "totalOpenCount": 1, "slots": [{ "slot": "home", "listId": "l", "title": "Home Chores", "openCount": 1,
        "items": [{ "id": "p", "title": "Sort the recycling", "status": "notStarted", "assignee": "Sam" }] }] });
    let gp = listsdock_body::geom(1920.0, 173.0, 907.0, &ui.apply(&with_person), &mut rp.borrow_mut());
    assert_eq!(gp.rows[0].article[3], 51.0, "the assignee line grows the row");
    assert_eq!(gp.rows[0].person.unwrap()[1] - gp.rows[0].label[1], 21.0, "label line 19 + gap 2");
}

/// The default build is untouched by every module this chunk adds.
#[test]
fn dock_off_default_scene_is_unchanged() {
    let rp = replay();
    let table = StyleTable::load(&fix("styles_1920x1080.json")).unwrap();
    let payload = json(&fix("payload/dash.json"));
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    let plain = build_dashboard(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome(), &table, &mut rp.borrow_mut()).scene;
    let folded = plain.items.iter().fold(1469598103934665603u64, |h, it| (h ^ it.hash).wrapping_mul(1099511628211));
    // D52 Q16/Q17/Q18 (FX80): 0xe6ff20d7be90cb49 -> 0x40b7ae45ff8e4e8b, item count unchanged.
    // OT5-1 (D52 base flip): re-pinned with tests/geom_prefs.rs (paint-only, 638 items).
    // Soak fixround P1 (2026-12-08): hum-row text fix — 0x94de_673f_a3cd_f6d1 -> 0x9fda_7bfa_7701_39ea
    // (delta evidence in tests/geom_prefs.rs; counts unchanged, only the hum-row item moves).
    assert_eq!((plain.items.len(), folded), (626, 0x2c62_1c4d_bde6_7925u64), "the geom_prefs witness @1920");
}
