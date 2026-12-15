//! F22i — the Messages page's LIVE loop: the exact write each press issues (method, path, header,
//! body bytes), the lazy read that only happens on a card's first open, the confirm arming, and the
//! one thing the page owes the rest of the kiosk: an added personal message reaches the LIVE
//! rotation pool.
//!
//! The stub is a loopback HTTP/1.1 server on `127.0.0.1:0` (the kiosk's literal-IPv4 dial rule,
//! `data/http.rs`) that also MUTATES its stored document on a write, so the re-read the loader does
//! after a Control write sees the same body the page sent.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::apps::control::Control;
use dashgo_kiosk::kiosk::textfield::{Mode, TextField};
use serde_json::{json, Value};

#[derive(Clone, Debug, Default)]
struct Req {
    head: String,
    body: String,
}

impl Req {
    fn method_path(&self) -> String {
        self.head.lines().next().unwrap_or("").to_string()
    }
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
    }
}

struct Stub {
    port: u16,
    seen: Arc<Mutex<Vec<Req>>>,
    docs: Arc<Mutex<HashMap<String, Value>>>,
}

impl Stub {
    fn start(docs: Vec<(&str, Value)>) -> Stub {
        let l = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let port = l.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let store = Arc::new(Mutex::new(docs.into_iter().map(|(k, v)| (k.to_string(), v)).collect::<HashMap<_, _>>()));
        let docs = Arc::clone(&store);
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = vec![0u8; 1 << 20];
                let Ok(n) = s.read(&mut buf) else { continue };
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let (head, body) = match text.find("\r\n\r\n") {
                    Some(i) => (text[..i].to_string(), text[i + 4..].to_string()),
                    None => (text.clone(), String::new()),
                };
                let path = head.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("").split('?').next().unwrap_or("").to_string();
                let method = head.lines().next().unwrap_or("").split(' ').next().unwrap_or("GET").to_string();
                log.lock().unwrap().push(Req { head, body: body.clone() });
                // A write is echoed back and, for the message adds, APPENDED to the stored document
                // (the Go server's own behaviour: the write answers the saved payload).
                let mut answer = docs.lock().unwrap().get(&path).cloned().unwrap_or_else(|| json!({}));
                if method == "POST" {
                    let sent: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                    if path == "/api/compliments/add" {
                        let mut doc = docs.lock().unwrap().get("/api/compliments").cloned().unwrap_or_else(|| json!({"messages": []}));
                        let mut msg = sent.clone();
                        if let Some(o) = msg.as_object_mut() {
                            o.insert("id".into(), json!(doc["messages"].as_array().map(|a| a.len() as i64 + 1).unwrap_or(1)));
                        }
                        if let Some(a) = doc.get_mut("messages").and_then(Value::as_array_mut) {
                            a.push(msg);
                        }
                        docs.lock().unwrap().insert("/api/compliments".into(), doc.clone());
                        docs.lock().unwrap().insert("/config/compliments.json".into(), doc.clone());
                        answer = doc;
                    }
                }
                let payload = answer.to_string();
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
            }
        });
        Stub { port, seen, docs: store }
    }

    fn take(&self) -> Vec<Req> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }

    fn posts(&self) -> Vec<Req> {
        self.take().into_iter().filter(|r| r.method_path().starts_with("POST ")).collect()
    }
}

const NOW: i64 = 1_797_000_000_000;

fn control(port: u16) -> Control {
    let mut c = Control::open(Some(port), Fresh::default(), NOW).expect("a console over the stub");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    c
}

fn compliments() -> Value {
    json!({
        "messages": [
            {"id": 1, "text": "Water the greenhouse seedlings.", "origin": "custom", "weight": 1},
            {"id": 2, "text": "Bin day is tomorrow.", "origin": "custom", "date": "11-28", "weight": 5}
        ],
        "removedDefaults": [],
        "defaultsCleared": false,
        "defaultEdits": {}
    })
}

fn docs() -> Vec<(&'static str, Value)> {
    vec![
        ("/api/status", json!({})),
        ("/api/compliments", compliments()),
        ("/api/temporary-messages", json!({"items": [{"id": 7, "text": "Dinner at six.", "expiresAt": NOW + 3_600_000, "weight": 500}]})),
        ("/api/scheduled-messages", json!({"items": [{
            "id": 4, "text": "Bins go out tonight.", "startDate": "2026-11-27", "startTime": "18:00",
            "endTime": "22:00", "endDate": "", "recurrence": "weekly", "days": [2], "weight": 25
        }]})),
        ("/api/birthdays", json!({"items": [{"id": 1, "name": "Sam Example", "date": "04-12"}]})),
        ("/api/celebrations", json!({"items": [{"id": 1, "label": "Founders Day", "date": "06-01"}]})),
        ("/api/message-sources", json!({
            "defs": [{"id": "jokes", "label": "Jokes", "providerLabels": ["ExampleJokes"]},
                     {"id": "facts", "label": "Facts", "keyEnv": ["EXAMPLE_KEY"]}],
            "prefs": {"enabled": ["jokes"]},
            "cache": {"items": [{"id": 9, "text": "A sample pulled joke.", "source": "ExampleJokes", "weight": 1}],
                      "sourceStatus": [{"id": "jokes", "ok": true, "servedByLabel": "ExampleJokes"}]}
        })),
    ]
}

/// `data-lazy`: nothing is fetched until a card's FIRST open, and a card that opened keeps its body
/// (1.5.26 never evicts a built body).
#[test]
fn each_card_reads_once_on_its_first_open_and_never_evicts() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("tab:content", 1);
    assert!(stub.take().iter().all(|r| !r.method_path().contains("/api/compliments")), "personal messages read eagerly");
    c.tap("sec:content:0", 2);
    let seen = stub.take();
    assert_eq!(seen.iter().filter(|r| r.method_path() == "GET /api/compliments HTTP/1.1").count(), 1, "{seen:?}");
    // `reconcileDefaultMessages()` posts ONCE before the read (`control-content-osk.js:112-119`).
    let rec = seen.iter().find(|r| r.method_path() == "POST /api/compliments/reconcile-defaults HTTP/1.1").expect("reconcile");
    // `defaultBuiltins()` is the 248-entry catalog (`data/default_builtins.rs`), and
    // `reconcileDefaultMessages()` posts it whole (`control-content-osk.js:116`).
    let rec_body: Value = serde_json::from_str(rec.body.trim()).expect("reconcile json");
    let msgs = rec_body["messages"].as_array().expect("messages array");
    assert_eq!(msgs.len(), 248, "the whole default catalog is reconciled");
    assert_eq!(msgs[0]["text"], "Looking sharp today.");
    assert!(msgs.last().unwrap()["text"].as_str().is_some_and(|t| !t.is_empty()));
    // Close and re-open: no second read.
    c.tap("sec:content:0", 3);
    c.tap("sec:content:0", 4);
    assert!(stub.take().iter().all(|r| !r.method_path().contains("/api/compliments")));
    // A second card reads its own route once.
    c.tap("sec:content:1", 5);
    assert_eq!(stub.take().iter().filter(|r| r.method_path() == "GET /api/temporary-messages HTTP/1.1").count(), 1);
    c.tap("sec:content:5", 6);
    assert_eq!(stub.take().iter().filter(|r| r.method_path() == "GET /api/compliments HTTP/1.1").count(), 1);
}

/// `_customBody({text})` + `date` + `weight` + `origin` (+ `id` on update), `control-content-osk.js:163-171`.
#[test]
fn the_personal_editor_posts_the_js_body_with_the_token() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:0", 1);
    stub.take();
    c.tap("msg:add", 2);
    {
        let f = c.content.as_mut().expect("content state").form.as_mut().expect("editor");
        f.fields[0].insert("Tidy the workshop shelf.");
        f.fields[1].insert("10-04");
    }
    c.tap("msg:weight:25", 3);
    c.tap("msg:save", 4);
    let posts = stub.posts();
    let add = posts.iter().find(|r| r.method_path() == "POST /api/compliments/add HTTP/1.1").expect("an add");
    assert_eq!(add.body, r#"{"text":"Tidy the workshop shelf.","date":"10-04","weight":25,"origin":"custom"}"#);
    assert_eq!(add.header("x-dashboard-token"), None, "an unlocked console sends no token header");
    assert_eq!(add.header("content-type").as_deref(), Some("application/json"));
    assert_eq!(c.msg, "Message added.");
    // An edit sends the same body plus `id`, to `/update`.
    c.tap("msg:edit:2", 5);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().expect("editor");
        f.fields[0].insert("!");
    }
    c.tap("msg:save", 6);
    let posts = stub.posts();
    let up = posts.iter().find(|r| r.method_path() == "POST /api/compliments/update HTTP/1.1").expect("an update");
    assert_eq!(up.body, r#"{"text":"Bin day is tomorrow.!","date":"11-28","weight":5,"origin":"custom","id":2}"#);
}

/// An empty message text is refused with the JS's own line and no write (`:166`).
#[test]
fn an_empty_message_is_refused_without_a_write() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:0", 1);
    stub.take();
    c.tap("msg:add", 2);
    c.tap("msg:save", 3);
    assert_eq!(c.msg, "Message text can't be empty.");
    assert!(stub.posts().is_empty(), "no write for an empty message");
    // FX67-1: the optional date is an `mmdd` `oskInput` (`control-content-osk.js:95` infers it from
    // the placeholder), so the field REWRITES typed digits into `MM-DD` (`_oskSetValue`,
    // `shared-osk.js:20-30`) and a bad date cannot be typed — it can only arrive from a STORED row,
    // which is what `editor(c)` seeds. That is the path the guard still owns.
    let row = json!({"id": 9, "text": "Dated", "origin": "custom", "date": "10/04", "weight": 1});
    c.content.as_mut().unwrap().form = Some(dashgo_kiosk::kiosk::apps::control_content_form::Form::build(0, &row, NOW));
    c.tap("msg:save", 4);
    assert_eq!(c.msg, "Date must be MM-DD, e.g. 10-04.");
    assert!(stub.posts().is_empty(), "no write for a bad date");
    // …and a field bound to the keyboard formats what the caps type (the same rule, from the OSK).
    let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
    f.fields[1].insert("1004");
    assert_eq!(c.content.as_ref().unwrap().form.as_ref().unwrap().value(1), "10-04");
}

/// `dashConfirmTap` arms a Del for 3 s: the first press writes nothing, the second posts `{id}`.
#[test]
fn a_delete_arms_before_it_fires() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:0", 1);
    stub.take();
    c.tap("msg:del:1", 2_000);
    assert!(stub.posts().is_empty(), "the first press only arms");
    c.tap("msg:del:1", 2_600);
    let posts = stub.posts();
    let del = posts.iter().find(|r| r.method_path() == "POST /api/compliments/delete HTTP/1.1").expect("the delete");
    assert_eq!(del.body, r#"{"id":1}"#);
    assert_eq!(c.msg, "Message removed.");
    // A press after the 3 s window arms again instead of firing.
    c.tap("msg:del:2", 10_000);
    c.tap("msg:del:2", 13_500);
    assert!(stub.posts().is_empty(), "a stale arm never fires");
}

/// The temporary and scheduled bodies (`control-message-schedules.js:21,132`).
#[test]
fn the_temporary_and_scheduled_writes_send_the_js_bodies() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:1", 1);
    stub.take();
    {
        // The temporary card paints its form with the card (`renderCtrlTempMessages`), so the field
        // exists on the first open — no editor button.
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        assert_eq!(f.sec, 1);
        f.fields[0].insert("Frost warning tonight.");
    }
    c.tap("msg:dur:360", 2);
    c.tap("msg:weight:100", 4);
    c.tap("msg:temp-add", 5);
    let posts = stub.posts();
    let add = posts.iter().find(|r| r.method_path() == "POST /api/temporary-messages/add HTTP/1.1").expect("temp add");
    assert_eq!(add.body, r#"{"text":"Frost warning tonight.","expires":"360m","weight":100}"#);
    c.tap("msg:temp-del:7", 6);
    let posts = stub.posts();
    assert_eq!(posts.iter().find(|r| r.method_path() == "POST /api/temporary-messages/delete HTTP/1.1").expect("temp del").body, r#"{"id":7}"#);

    c.tap("sec:content:2", 7);
    stub.take();
    c.tap("msg:sched-add", 8);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        f.fields[0].insert("Recycling goes out.");
        // `localDateISO()` at the console's own wall clock (`Date.now()`, not the press time).
        assert_eq!(f.value(1), "2026-12-11");
        assert_eq!(f.value(2), "08:00");
        assert_eq!(f.value(3), "21:00");
    }
    c.tap("msg:rec:weekly", 9);
    c.tap("msg:day:1", 10);
    c.tap("msg:sched-save", 11);
    let posts = stub.posts();
    let add = posts.iter().find(|r| r.method_path() == "POST /api/scheduled-messages/add HTTP/1.1").expect("sched add");
    // The JS's ten keys in literal order; `dayFromISO` seeded the pinned Friday and the press added
    // Monday (`msg:day:1`).
    assert_eq!(
        add.body,
        r#"{"text":"Recycling goes out.","startDate":"2026-12-11","startTime":"08:00","endTime":"21:00","endDate":"","recurrence":"weekly","weight":25,"days":[1,5],"intervalMonths":2,"intervalWeeks":3}"#
    );
    c.tap("msg:sched-edit:4", 12);
    c.tap("msg:sched-save", 13);
    let posts = stub.posts();
    assert_eq!(
        posts.iter().find(|r| r.method_path() == "POST /api/scheduled-messages/update HTTP/1.1").expect("sched update").body,
        r#"{"text":"Bins go out tonight.","startDate":"2026-11-27","startTime":"18:00","endTime":"22:00","endDate":"","recurrence":"weekly","weight":25,"days":[2],"intervalMonths":2,"intervalWeeks":3,"id":4}"#
    );
}

/// Birthdays, celebrations and the feed providers (`control-special-feeds.js:49-56,93-100,184-196,237-238`).
#[test]
fn the_date_and_feed_writes_send_the_js_bodies() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:3", 1);
    stub.take();
    c.tap("msg:bday-add", 2);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        f.fields[0].insert("Robin Example");
        f.fields[1].insert("07-19");
    }
    c.tap("msg:bday-save", 3);
    let posts = stub.posts();
    assert_eq!(posts.iter().find(|r| r.method_path() == "POST /api/birthdays/add HTTP/1.1").expect("bday").body, r#"{"name":"Robin Example","date":"07-19"}"#);
    c.tap("sec:content:4", 4);
    stub.take();
    c.tap("msg:celeb-add", 5);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        f.fields[0].insert("Garden Party");
        f.fields[1].insert("2027-05-01");
    }
    c.tap("msg:celeb-save", 6);
    let posts = stub.posts();
    // QUIRK (1.5.26's own): a NEW celebration's date field opens in `mmdd` mode
    // (`control-special-feeds.js:89`), so a typed `2027-05-01` is reformatted to `20-27` — a yearly
    // date. The body is the reformatted value, exactly what the JS would post.
    assert_eq!(posts.iter().find(|r| r.method_path() == "POST /api/celebrations/add HTTP/1.1").expect("celeb").body, r#"{"label":"Garden Party","date":"20-27"}"#);
    c.tap("sec:content:7", 7);
    stub.take();
    c.tap("msg:src:facts", 8);
    c.tap("msg:save-sel", 9);
    let posts = stub.posts();
    assert_eq!(
        posts.iter().find(|r| r.method_path() == "POST /api/message-sources HTTP/1.1").expect("sources").body,
        r#"{"enabled":["jokes","facts"],"refresh":false,"manual":false}"#
    );
    c.tap("msg:refresh", 10);
    let posts = stub.posts();
    assert_eq!(posts.iter().find(|r| r.method_path() == "POST /api/message-sources/refresh HTTP/1.1").expect("refresh").body, r#"{"manual":true}"#);
    c.tap("sec:content:6", 11);
    stub.take();
    c.tap("msg:feed-edit:9", 12);
    c.tap("msg:feed-save", 13);
    let posts = stub.posts();
    assert_eq!(
        posts.iter().find(|r| r.method_path() == "POST /api/message-sources/item/update HTTP/1.1").expect("item update").body,
        r#"{"id":9,"text":"A sample pulled joke.","weight":1}"#
    );
}

/// `Restore all` / confirm-armed `Hide all` / one default's toggle (`control-content-osk.js:221-256`).
#[test]
fn the_default_message_writes_send_the_js_bodies() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:5", 1);
    stub.take();
    c.tap("msg:restore-all", 2);
    let posts = stub.posts();
    assert_eq!(posts.iter().find(|r| r.method_path() == "POST /api/compliments/defaults/add-all HTTP/1.1").expect("add-all").body, r#"{}"#);
    c.tap("msg:hide-all", 3_000);
    assert!(stub.posts().is_empty(), "Hide all is confirm-armed");
    c.tap("msg:hide-all", 3_400);
    let posts = stub.posts();
    let rm: Value = serde_json::from_str(posts.iter().find(|r| r.method_path() == "POST /api/compliments/defaults/remove-all HTTP/1.1").expect("remove-all").body.trim()).expect("remove-all json");
    let keys = rm["keys"].as_array().expect("keys");
    assert_eq!(keys.len(), 248, "`defaultKeys()` covers the whole catalog");
    assert_eq!(keys[0], "looking sharp today.");
    // The toggle's own body: `{key, legacyKeys, removed, allKeys}` (`:252`).
    {
        let st = c.content.as_mut().unwrap();
        st.builtins = vec![json!({"text": "You've got this.", "legacyKeys": ["You got this."]})];
    }
    c.tap("msg:toggle:0", 4);
    let posts = stub.posts();
    assert_eq!(
        posts.iter().find(|r| r.method_path() == "POST /api/compliments/defaults/toggle HTTP/1.1").expect("toggle").body,
        r#"{"key":"you've got this.","legacyKeys":["you got this."],"removed":true,"allKeys":["you've got this."]}"#
    );
}

/// The loop the brief asks for: a personal message added through the page's OWN write reaches the
/// live rotation pool on the next data load. 1.5.26 calls `loadCompliments()` after every Control
/// write (`control-content-osk.js:171`) — the native loader re-reads `/config/compliments.json`
/// (the same document `/api/compliments/add` writes) and `assemble_comp_list` draws from it
/// (`kiosk/rotator.rs:214`).
#[test]
fn an_added_personal_message_enters_the_rotation_pool() {
    use dashgo_kiosk::messages::pool::{assemble_comp_list, PoolPayloads};
    use dashgo_kiosk::time::tz::Zone;
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    let before = dashgo_kiosk::data::load_dashboard(stub.port);
    let docs_before = PoolPayloads {
        compliments: &before.messages.raw_compliments,
        message_cache: &before.messages.raw_message_cache,
        temp_messages: &Value::Array(before.messages.temp_items.clone()),
        scheduled_messages: &Value::Array(before.messages.scheduled_items.clone()),
    };
    let zone = Zone::load_default();
    let pool_before = assemble_comp_list(&docs_before, &Value::Array(Vec::new()), NOW as f64, &zone);
    let texts = |p: &[Value]| p.iter().filter_map(|m| m.get("text").and_then(Value::as_str).map(str::to_string)).collect::<Vec<_>>();
    assert!(!texts(&pool_before).iter().any(|t| t == "Tidy the workshop shelf."), "{:?}", texts(&pool_before));
    // The page's own write.
    c.tap("sec:content:0", 1);
    c.tap("msg:add", 2);
    c.content.as_mut().unwrap().form.as_mut().unwrap().fields[0].insert("Tidy the workshop shelf.");
    c.tap("msg:save", 3);
    assert_eq!(c.msg, "Message added.");
    // The dashboard's next load (the loop's `Loader`) sees it.
    let after = dashgo_kiosk::data::load_dashboard(stub.port);
    let docs_after = PoolPayloads {
        compliments: &after.messages.raw_compliments,
        message_cache: &after.messages.raw_message_cache,
        temp_messages: &Value::Array(after.messages.temp_items.clone()),
        scheduled_messages: &Value::Array(after.messages.scheduled_items.clone()),
    };
    let pool_after = assemble_comp_list(&docs_after, &Value::Array(Vec::new()), NOW as f64, &zone);
    assert!(texts(&pool_after).iter().any(|t| t == "Tidy the workshop shelf."), "{:?}", texts(&pool_after));
    let _ = stub.docs.lock().unwrap().len();
}

/// F27e gate gap, half 1: the EDIT branch of the birthday save. `bday_save` picks
/// `/api/birthdays/update` and puts the row's `id` in the body only when the editor was opened from
/// a row (`control-special-feeds.js:53`: `if(item){ body.id=item.id; res=await api("/api/birthdays/update",…)`),
/// while `add` omits the id entirely — the two paths are not the same request.
#[test]
fn editing_a_birthday_posts_the_update_branch_with_the_row_id() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:3", 1);
    c.tap("msg:bday-edit:1", 2);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        assert_eq!(f.id, Some(1), "the edit arm must carry the tapped row's id");
        // The editor prefills from the row (`control-special-feeds.js:44-45`); rename and move it.
        let (ph0, m0) = (f.fields[0].placeholder.clone(), f.fields[0].mode);
        let (ph1, m1) = (f.fields[1].placeholder.clone(), f.fields[1].mode);
        f.fields[0] = TextField::new(&ph0, "Sam Renamed", m0);
        f.fields[1] = TextField::new(&ph1, "08-30", m1);
    }
    stub.take();
    c.tap("msg:bday-save", 3);
    let all = stub.take();
    let posts: Vec<&Req> = all.iter().filter(|r| r.method_path().starts_with("POST ")).collect();
    assert_eq!(posts.len(), 1, "exactly one write: {:?}", paths(&all));
    assert_eq!(posts[0].method_path(), "POST /api/birthdays/update HTTP/1.1");
    assert_eq!(posts[0].body, r#"{"name":"Sam Renamed","date":"08-30","id":1}"#);
    assert_eq!(c.msg, "Birthday updated.");
    assert!(c.content.as_mut().unwrap().form.is_none(), "the editor closes after a saved update");
    assert_reread_after_write(&all, "GET /api/birthdays HTTP/1.1");
}

/// F27e gate gap, half 2: the celebration edit branch, on a one-time (`YYYY-MM-DD`) row so the
/// field is in `date` mode rather than the `mmdd` mode a NEW celebration gets. The two modes produce
/// different bytes for the same keystrokes, so gating only the `mmdd` add (above) proves nothing
/// about this path (`control-special-feeds.js:89,97`).
#[test]
fn editing_a_one_time_celebration_keeps_the_full_date_and_posts_the_id() {
    let mut d = docs();
    for (k, v) in d.iter_mut() {
        if *k == "/api/celebrations" {
            v["items"].as_array_mut().unwrap().push(json!({"id": 2, "label": "Anniversary", "date": "2031-03-14"}));
        }
    }
    let stub = Stub::start(d);
    let mut c = control(stub.port);
    c.tap("sec:content:4", 1);
    c.tap("msg:celeb-edit:2", 2);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        assert_eq!(f.id, Some(2));
        assert_eq!(f.fields[1].mode, Mode::Date, "a YYYY-MM-DD row opens its date field in date mode, not mmdd");
        let (ph, m) = (f.fields[0].placeholder.clone(), f.fields[0].mode);
        f.fields[0] = TextField::new(&ph, "Anniversary Renamed", m);
        let (ph1, m1) = (f.fields[1].placeholder.clone(), f.fields[1].mode);
        f.fields[1] = TextField::new(&ph1, "2031-03-15", m1);
    }
    stub.take();
    c.tap("msg:celeb-save", 3);
    let all = stub.take();
    let posts: Vec<&Req> = all.iter().filter(|r| r.method_path().starts_with("POST ")).collect();
    assert_eq!(posts.len(), 1, "exactly one write: {:?}", paths(&all));
    assert_eq!(posts[0].method_path(), "POST /api/celebrations/update HTTP/1.1");
    // The date survives as a full ISO date: `date` mode does not squash it to `31-03` the way the
    // `mmdd` mode of the add path squashes a typed ISO date (see the quirk note above).
    assert_eq!(posts[0].body, r#"{"label":"Anniversary Renamed","date":"2031-03-15","id":2}"#);
    assert_eq!(c.msg, "Celebration updated.");
    assert_reread_after_write(&all, "GET /api/celebrations HTTP/1.1");
}

/// The validation gate runs on the edit branch too, and the JS's guard returns BEFORE the request,
/// so a bad edit must send nothing rather than blanking the row (`control-special-feeds.js:50,95`).
#[test]
fn a_bad_edit_date_writes_nothing() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:3", 1);
    c.tap("msg:bday-edit:1", 2);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        let (ph, m) = (f.fields[1].placeholder.clone(), f.fields[1].mode);
        f.fields[1] = TextField::new(&ph, "not-a-date", m);
    }
    stub.take();
    c.tap("msg:bday-save", 3);
    assert_eq!(c.msg, "Use a name and MM-DD date.");
    assert!(stub.posts().is_empty(), "a rejected edit sends no request at all");
    assert!(c.content.as_mut().unwrap().form.is_some(), "the editor stays open with what was typed");
}

/// The update branch on the YEARLY (`mmdd`) celebration row: the same `form.id` path switch
/// (`control-special-feeds.js:97-100`) with the `mmdd` field mode a `MM-DD` row opens, and the JS's
/// own body (`{label,date}` then `body.id=item.id`) and success line.
#[test]
fn editing_a_yearly_celebration_posts_the_update_route_with_the_id() {
    let stub = Stub::start(docs());
    let mut c = control(stub.port);
    c.tap("sec:content:4", 1);
    c.tap("msg:celeb-edit:1", 2);
    {
        let f = c.content.as_mut().unwrap().form.as_mut().unwrap();
        assert_eq!(f.id, Some(1), "the edit arm must carry the tapped row's id");
        assert_eq!(f.fields[1].mode, Mode::Mmdd, "a MM-DD row opens its date field in mmdd mode (`:89`)");
        let (ph, m) = (f.fields[0].placeholder.clone(), f.fields[0].mode);
        f.fields[0] = TextField::new(&ph, "Founders Day Renamed", m);
        let (ph1, m1) = (f.fields[1].placeholder.clone(), f.fields[1].mode);
        f.fields[1] = TextField::new(&ph1, "06-02", m1);
    }
    stub.take();
    c.tap("msg:celeb-save", 3);
    let all = stub.take();
    let posts: Vec<&Req> = all.iter().filter(|r| r.method_path().starts_with("POST ")).collect();
    assert_eq!(posts.len(), 1, "exactly one write: {:?}", paths(&all));
    assert_eq!(posts[0].method_path(), "POST /api/celebrations/update HTTP/1.1");
    assert_eq!(posts[0].body, r#"{"label":"Founders Day Renamed","date":"06-02","id":1}"#);
    assert_eq!(c.msg, "Celebration updated.");
    assert!(c.content.as_mut().unwrap().form.is_none(), "the editor closes after a saved update");
    assert_reread_after_write(&all, "GET /api/celebrations HTTP/1.1");
}

fn paths(reqs: &[Req]) -> Vec<String> {
    reqs.iter().map(|r| r.method_path()).collect()
}

/// The JS re-renders a saved row from a fresh read (`items=res.items||items; … renderCtrl*`), so the
/// card's GET must come AFTER its POST — a re-read ordered before the write would paint the old row.
fn assert_reread_after_write(all: &[Req], get: &str) {
    let seq = paths(all);
    let at = seq.iter().rposition(|m| m.starts_with("POST ")).expect("the write");
    assert!(seq.iter().skip(at + 1).any(|m| m == get), "the card must be re-read after the write, saw {seq:?}");
}
