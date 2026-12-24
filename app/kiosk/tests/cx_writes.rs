//! The exact request behind every button that changes something: route, body and PIN token. The
//! bodies are the ones the browser console sent, so the server sees no difference.
mod cx_stub;
use cx_stub::{open, replay, tap_tag, Stub};
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps::control_confirm::needs;
use dashgo_kiosk::render::Replay;
use serde_json::{json, Value};

/// A PIN-protected console, unlocked on its own pad.
fn unlocked(edit: impl FnOnce(&mut Value), rp: &mut Replay) -> (Stub, Session) {
    let stub = Stub::with(|r| {
        r["/api/lock/status"]["enabled"] = json!(true);
        r["POST /api/lock/unlock"] = json!({ "ok": true, "token": "tok", "timeout": "session", "timeoutLabel": "Until idle", "ttl": 900 });
        edit(r);
    });
    let mut s = open(&stub, (1920.0, 1080.0), rp);
    assert!(stub.all().iter().all(|r| r.path == "/api/lock/status" && r.token.is_empty()), "a locked console reads only its lock: {:?}", stub.all());
    for k in ["pin:2", "pin:4", "pin:6", "pin:8", "pin:ok"] {
        tap_tag(&mut s, rp, k);
    }
    let unlock = stub.all().into_iter().find(|r| r.path == "/api/lock/unlock").expect("the pad posts");
    assert_eq!(unlock.body, r#"{"pin":"2468"}"#);
    (stub, s)
}

fn go(s: &mut Session, rp: &mut Replay, page: &str) {
    tap_tag(s, rp, &format!("tab:{}", page.split('/').next().unwrap()));
    if page.contains('/') {
        tap_tag(s, rp, &format!("nav:{page}"));
    }
}

/// Press `tags` on `page` (twice where a second tap confirms); the writes, each checked for the token.
fn sent(page: &str, tags: &[&str], edit: impl FnOnce(&mut Value)) -> (Vec<(String, String)>, String) {
    let mut rp = replay();
    let (stub, mut s) = unlocked(edit, &mut rp);
    go(&mut s, &mut rp, page);
    let n = stub.all().len();
    for t in tags {
        tap_tag(&mut s, &mut rp, t);
        if needs(t) {
            assert!(!stub.all()[n..].iter().any(|r| r.method == "POST"), "{t} acted on the first tap");
            tap_tag(&mut s, &mut rp, t);
        }
    }
    s.settle_ctl(2_000, &mut rp);
    let all = stub.all()[n..].to_vec();
    assert!(all.iter().all(|r| r.token == "tok"), "{page} {tags:?}: a request without the PIN token: {all:?}");
    (all.into_iter().filter(|r| r.method == "POST").map(|r| (r.path, r.body)).collect(), s.control.as_ref().map(|c| c.msg.clone()).unwrap_or_default())
}

#[test]
fn every_write_sends_its_exact_request() {
    let rows = [
        ("overview", "act:sync", "/api/calendars/sync", "{}"),
        ("overview", "act:doctor", "/api/doctor", r#"{"fix":false,"plan":false}"#),
        ("overview", "act:restart", "/api/browser/restart", "{}"),
        ("display/theme", "theme:act:1", "/api/seasonal", r#"{"enabled":true}"#),
        ("display/maps", "map:cleanup", "/api/maps/cleanup", "{}"),
        ("display/maps", "map:clear-images", "/api/maps/clear", "{}"),
        ("display/maps", "map:clear-tiles", "/api/maps/clear", r#"{"clearTiles":true}"#),
        ("display/maps", "map:clear-all", "/api/maps/clear", r#"{"clearGeocodes":true,"clearProvider":true,"clearTiles":true}"#),
        ("display/screen", "scr:off", "/api/display/off", "{}"),
        ("display/screen", "scr:on", "/api/display/on", "{}"),
        ("calendars/cals", "cal:toggle:/calendars/household.ics", "/api/calendars/toggle", r#"{"name":"Household plans","url":"/calendars/household.ics"}"#),
        ("calendars/cals", "cal:ptoggle:/calendars/studio.ics", "/api/calendars/toggle", r#"{"name":"Studio bookings","url":"/calendars/studio.ics"}"#),
        ("calendars/cals", "cal:appout:chores:1", "/api/calendars/manage/app-output", r#"{"owner":"chores","enabled":true}"#),
        ("calendars/cals", "cal:restore:t-1", "/api/calendars/manage/restore", r#"{"id":"t-1"}"#),
        ("calendars/connect", "cal:pdiscover", "/api/calendars/private/discover", "{}"),
        ("calendars/connect", "cal:pact:remote:7:0", "/api/calendars/private/activate", r#"{"pair":"acct-1","remoteId":"r7","editable":false}"#),
        ("calendars/connect", "cal:pact:remote:7:1", "/api/calendars/private/activate", r#"{"pair":"acct-1","remoteId":"r7","editable":true}"#),
        ("calendars/connect", "cal:wb:pin", "/api/calendar/writeback/config", r#"{"enabled":false,"requirePin":true,"calendars":[{"source":"/calendars/studio.ics","enabled":true}]}"#),
        ("calendars/sched", "hsc:restore:recycling:2026-12-01", "/api/household-schedules/override", r#"{"ruleId":"recycling","nominalDate":"2026-12-01","action":"clear"}"#),
        ("calendars/data", "cal:cache:rebuild", "/api/cache/rebuild", r#"{"force":true}"#),
        ("calendars/data", "cal:cache:clear", "/api/cache/rebuild", r#"{"force":true,"clear":true}"#),
        ("calendars/data", "cal:repair", "/api/calendars/manage/repair", "{}"),
        ("calendars/data", "cal:moon:update", "/api/moon/update", "{}"),
        ("calendars/data", "calh:sync", "/api/calendars/sync", "{}"),
        ("content/msgs", "msg:del:1", "/api/compliments/delete", r#"{"id":1}"#),
        ("content/msgs", "msg:temp-del:7", "/api/temporary-messages/delete", r#"{"id":7}"#),
        ("content/msgs", "msg:sched-del:4", "/api/scheduled-messages/delete", r#"{"id":4}"#),
        ("content/dates", "msg:bday-del:1", "/api/birthdays/delete", r#"{"id":1}"#),
        ("content/dates", "msg:celeb-del:1", "/api/celebrations/delete", r#"{"id":1}"#),
        ("content/builtins", "msg:restore-all", "/api/compliments/defaults/add-all", "{}"),
        ("content/feeds", "msg:refresh", "/api/message-sources/refresh", r#"{"manual":true}"#),
        ("content/feeds", "msg:save-sel", "/api/message-sources", r#"{"enabled":["jokes","quotes"],"refresh":false,"manual":false}"#),
        ("content/feeds", "msg:feed-del:9", "/api/message-sources/item/delete", r#"{"id":9}"#),
        ("control/lists", "set:todo:dock:on", "/api/todo/dock", r#"{"enabled":true}"#),
        ("control/lists", "set:todo:slot:todo", "/api/todo/dock/slots", r#"{"slots":{"grocery":true,"todo":false}}"#),
        ("control/sec", "set:sec:timing:5m", "/api/lock/config", r#"{"timeout":"5m"}"#),
        ("system/update", "sys:update-run", "/api/update", "{}"),
        // The server starts this one on a request with no body at all.
        ("system/update", "sys:pkg-run", "/api/system-update", ""),
        ("system/backups", "sys:backup-create", "/api/backup", "{}"),
        ("system/backups", "sys:backup-prune", "/api/backup/prune", r#"{"keep":1}"#),
        ("system/diag", "sys:diag-check", "/api/doctor", r#"{"fix":false,"plan":false}"#),
        ("system/diag", "sys:diag-plan", "/api/doctor", r#"{"fix":false,"plan":true}"#),
        ("system/diag", "sys:diag-repair", "/api/doctor", r#"{"fix":true,"plan":false}"#),
        ("system/diag", "sys:diag-export", "/api/diagnostics", "{}"),
        ("system/term", "sys:term-open", "/api/terminal/open", "{}"),
        ("system/power", "sys:power-off", "/api/poweroff", "{}"),
        ("system/power", "sys:power-reboot", "/api/reboot", "{}"),
    ];
    for (page, tag, route, body) in rows {
        let (got, _) = sent(page, &[tag], |_| {});
        assert_eq!(got, [(route.to_string(), body.to_string())], "{page} {tag}");
    }
}

/// The settings file is saved whole: the changed key, and every other key as it was read.
#[test]
fn a_settings_choice_saves_the_whole_file() {
    let rows = [
        ("display/visual", "vis:icon:bold", "weatherIconStyle", json!("bold")),
        ("calendars/layout", "lay:start:6", "firstDayOfWeek", json!(6)),
        ("calendars/layout", "lay:week:1", "showIsoWeekNumbers", json!(true)),
    ];
    for (page, tag, key, want) in rows {
        let (got, _) = sent(page, &[tag], |r| r["/config/settings.json"]["rowHeight"] = json!(245));
        assert_eq!((got.len(), got[0].0.as_str()), (1, "/api/settings"));
        let v: Value = serde_json::from_str(&got[0].1).unwrap();
        assert_eq!((&v[key], &v["rowHeight"]), (&want, &json!(245)), "{tag}");
        assert_eq!(v.as_object().unwrap().len(), 35, "{tag}: the complete file");
    }
}

#[test]
fn a_map_download_covers_two_weeks_back_and_ninety_days_on() {
    let (got, _) = sent("display/maps", &["map:prewarm"], |_| {});
    let v: Value = serde_json::from_str(&got[0].1).unwrap();
    assert_eq!((v["windowEnd"].as_i64().unwrap() - v["windowStart"].as_i64().unwrap()) / 86_400_000, 104);
    assert_eq!(v["eventMaps"], json!(true));
}

#[test]
fn a_schedule_rule_is_paused_or_removed_inside_the_whole_document() {
    let doc = |tag: &str| -> Value { serde_json::from_str(&sent("calendars/sched", &[tag], |_| {}).0[0].1).unwrap() };
    let v = doc("hsc:toggle:trash:1");
    assert_eq!(v["schedules"]["pickups"][0]["enabled"], json!(false));
    assert_eq!(v["schedules"]["paydays"].as_array().unwrap().len(), 1);
    let v = doc("hsc:remove:payday");
    assert_eq!((v["schedules"]["paydays"].as_array().unwrap().len(), v["schedules"]["pickups"].as_array().unwrap().len()), (0, 2));
}

#[test]
fn a_typed_message_goes_out_the_way_it_was_composed() {
    let typed = ["msg:focus:0", "osk:key:a", "osk:key:b"];
    let run = |rest: &[&str]| {
        let mut tags = vec!["msg:add"];
        let (kind, rest) = rest.split_first().unwrap();
        tags.push(kind);
        tags.extend(typed);
        tags.extend(rest);
        let (got, msg) = sent("content/msgs", &tags, |_| {});
        assert!(!got.is_empty(), "{tags:?}: {msg}");
        got
    };
    let got = run(&["ui:kind:1", "msg:dur:360", "msg:weight:100", "msg:temp-add"]);
    assert_eq!(got, [("/api/temporary-messages/add".to_string(), r#"{"text":"Ab","expires":"360m","weight":100}"#.to_string())]);
    let got = run(&["ui:kind:2", "msg:rec:weekly", "msg:day:1", "msg:sched-save"]);
    let want = r#"{"text":"Ab","startDate":"2026-12-11","startTime":"08:00","endTime":"21:00","endDate":"","recurrence":"weekly","weight":25,"days":[1,5],"intervalMonths":2,"intervalWeeks":3}"#;
    assert_eq!(got, [("/api/scheduled-messages/add".to_string(), want.to_string())]);
    let (got, _) = sent("content/msgs", &["msg:sched-edit:4", "msg:sched-save"], |_| {});
    assert!(got[0].0 == "/api/scheduled-messages/update" && got[0].1.ends_with(r#""id":4}"#), "{got:?}");
}

#[test]
fn a_person_is_renamed_from_the_name_they_have() {
    let open = ["ui:person:p-a", "set:people:rename:p-a"];
    let del = "osk:key:\u{232b}";
    let tags = [open[0], open[1], "osk:people:rename:p-a", del, "osk:key:b", "osk:key:hide", "pp:rename-save"];
    let (got, msg) = sent("control/people", &tags, |_| {});
    let v: Value = serde_json::from_str(&got[0].1).unwrap();
    assert_eq!((got.len(), got[0].0.as_str(), v["op"].as_str(), v["id"].as_str()), (1, "/api/household/people", Some("rename"), Some("p-a")));
    assert!(v["name"].as_str().unwrap().to_lowercase() == "person b", "{v}");
    assert_eq!(msg, "People updated.");
    assert!(sent("control/people", &[open[0], open[1], "pp:cancel"], |_| {}).0.is_empty());
}

#[test]
fn an_inbox_pin_must_match_before_it_is_saved() {
    let digits = |last: &'static str| vec!["pp:d:1", "pp:d:2", "pp:d:3", last, "pp:ok"];
    let form = |confirm: &'static str| {
        let mut t = vec!["ui:person:p-a", "set:people:pin:p-a", "pp:edit:pin"];
        t.extend(digits("pp:d:4"));
        t.push("pp:edit:confirm");
        t.extend(digits(confirm));
        t.push("pp:pin-save");
        t
    };
    let (got, msg) = sent("control/people", &form("pp:d:5"), |_| {});
    assert!(got.is_empty());
    assert_eq!(msg, "The personal inbox PIN entries do not match.");
    let (got, msg) = sent("control/people", &form("pp:d:4"), |_| {});
    assert_eq!(got[0].0, "/api/household/people/inbox-pin/set");
    assert_eq!(serde_json::from_str::<Value>(&got[0].1).unwrap(), json!({ "personId": "p-a", "pin": "1234" }));
    assert_eq!(msg, "Personal inbox PIN saved.");
}

/// The keypad covers the console: a press beside it reaches nothing underneath.
#[test]
fn nothing_under_the_inbox_keypad_can_be_pressed() {
    let mut rp = replay();
    let (stub, mut s) = unlocked(|_| {}, &mut rp);
    go(&mut s, &mut rp, "control/people");
    let tab = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "tab:display").unwrap().rect;
    for t in ["ui:person:p-a", "set:people:pin:p-a", "pp:edit:pin"] {
        tap_tag(&mut s, &mut rp, t);
    }
    let n = stub.all().len();
    for (x, y) in [(tab[0] + 20.0, tab[1] + 20.0), (4.0, 4.0)] {
        s.tap(x, y, cx_stub::NOW, &mut rp);
        assert!(s.control_build.as_ref().unwrap().hits.iter().any(|h| h.tag == "pp:ok"), "the keypad stays");
    }
    assert_eq!(stub.all().len(), n);
}

#[test]
fn phone_notification_switches_send_all_three_flags() {
    let on = |r: &mut Value| {
        for k in ["routeConfigured", "deliveryEnabled"] {
            r["/api/household/people"]["people"][0]["notifications"][k] = json!(true);
        }
    };
    let (got, _) = sent("control/people", &["ui:person:p-a", "set:people:notif:p-a:urgentHousehold"], on);
    assert_eq!(got[0].0, "/api/household/people/notifications");
    assert_eq!(serde_json::from_str::<Value>(&got[0].1).unwrap(), json!({ "personId": "p-a", "urgentHousehold": true, "privateMessages": false, "privatePreviews": false }));
}

#[test]
fn the_visibility_popup_toggles_one_calendar_or_shows_them_all() {
    let list = |r: &mut Value| {
        r["/api/calendars"] = json!([{ "name": "Household plans", "url": "/calendars/household.ics", "enabled": true, "color": "teal" }, { "name": "Workshop rota", "url": "/calendars/workshop.ics", "enabled": false, "color": "blue" }]);
        r["POST /api/calendars/toggle"] = json!({ "name": "Household plans", "enabled": false });
    };
    let (got, msg) = sent("calendars/cals", &["cal:quick", "cv:chip:0"], list);
    assert_eq!(got, [("/api/calendars/toggle".to_string(), r#"{"name":"Household plans","url":"/calendars/household.ics"}"#.to_string())]);
    assert_eq!(msg, "Household plans hidden.");
    let (got, _) = sent("calendars/cals", &["cal:quick", "cv:all", "cv:close"], list);
    assert_eq!(got, [("/api/calendars/toggle".to_string(), r#"{"name":"Workshop rota","url":"/calendars/workshop.ics"}"#.to_string())], "only the hidden one changes");
}

/// Turning the screen off closes the console; the request still goes out.
#[test]
fn screen_off_closes_and_sends() {
    let mut rp = replay();
    let (stub, mut s) = unlocked(|_| {}, &mut rp);
    let r = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "act:screenoff").expect("on Overview").rect;
    let out = s.tap(r[0] + 20.0, r[1] + 20.0, cx_stub::NOW, &mut rp);
    assert_eq!(out, dashgo_kiosk::kiosk::osk_host::TapOut::Outside);
    for _ in 0..400 {
        if stub.posts().iter().any(|(p, _)| p == "/api/display/off") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no /api/display/off: {:?}", stub.posts());
}

/// A page is read when it is opened: not before, and not again while it just sits there.
#[test]
fn a_page_reads_when_opened_and_not_while_idle() {
    let mut rp = replay();
    let (stub, mut s) = unlocked(|_| {}, &mut rp);
    let reads = |p: &str| stub.gets().iter().filter(|g| g.split('?').next() == Some(p)).count();
    for (page, route) in [("system/term", "/api/terminal/status"), ("content/msgs", "/api/compliments"), ("calendars/cals", "/api/calendars/manage"), ("control/people", "/api/household/people")] {
        assert_eq!(reads(route), 0, "{route} ahead of time");
        go(&mut s, &mut rp, page);
        assert!(reads(route) >= 1, "{route}");
        let n = stub.gets().len();
        for i in 1..60 {
            s.tick_control(cx_stub::NOW + i * 1_000, &mut rp);
        }
        s.settle_ctl(500, &mut rp);
        assert_eq!(stub.gets().len(), n, "{page} read again on its own");
    }
}

/// Opening the built-in messages sends the shipped list, so the server can match edits to it.
#[test]
fn the_built_in_messages_are_reconciled_when_read() {
    let mut rp = replay();
    let (stub, mut s) = unlocked(|_| {}, &mut rp);
    go(&mut s, &mut rp, "content/builtins");
    let (_, body) = stub.posts().into_iter().find(|(p, _)| p == "/api/compliments/reconcile-defaults").expect("reconcile");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["messages"].as_array().unwrap().len(), 248);
}

/// Six quick taps on the track name switch the update track; five, or a pause, do nothing.
#[test]
fn the_update_track_needs_six_quick_taps() {
    let mut rp = replay();
    let (stub, mut s) = unlocked(|_| {}, &mut rp);
    go(&mut s, &mut rp, "system/update");
    let toggles = |stub: &Stub| stub.posts().into_iter().filter(|(p, _)| p == "/api/update/track/toggle").collect::<Vec<_>>();
    let mut taps = |n: i64, from: i64| (0..n).for_each(|i| cx_stub::tap_tag_at(&mut s, &mut rp, "sys:track", cx_stub::NOW + from + i * 600));
    taps(5, 0);
    taps(5, 4_000);
    assert!(toggles(&stub).is_empty());
    taps(6, 8_000);
    assert_eq!(toggles(&stub), [("/api/update/track/toggle".to_string(), "{}".to_string())]);
}
