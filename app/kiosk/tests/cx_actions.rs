//! What the console SENDS: each control pressed where it was painted, and the request read back off
//! a loopback server. The restored functions and every two-tap action are pinned here.
mod cx_stub;
use cx_stub::{open, replay, tap_tag, tap_tag_at, Stub, NOW};
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps::control_confirm::needs;
use dashgo_kiosk::render::Replay;
use serde_json::{json, Value};

const VP: (f64, f64) = (1920.0, 1080.0);

fn page(stub: &Stub, path: &str, rp: &mut Replay) -> Session {
    let mut s = open(stub, VP, rp);
    tap_tag(&mut s, rp, &format!("tab:{}", path.split('/').next().unwrap()));
    tap_tag(&mut s, rp, &format!("nav:{path}"));
    s
}

/// Press `tags` in turn on `path`; the writes that came out, bodies parsed.
fn sent_by(stub: Stub, path: &str, tags: &[&str]) -> Vec<(String, Value)> {
    let mut rp = replay();
    let mut s = page(&stub, path, &mut rp);
    let before = stub.posts().len();
    for t in tags {
        tap_tag(&mut s, &mut rp, t);
    }
    stub.posts()[before..].iter().map(|(p, b)| (p.clone(), serde_json::from_str(b).unwrap_or(Value::Null))).collect()
}

fn sent(path: &str, tags: &[&str]) -> Vec<(String, Value)> {
    sent_by(Stub::start(), path, tags)
}

fn has(got: &[(String, Value)], path: &str, want: Value) {
    let ok = got.iter().any(|(p, b)| p == path && want.as_object().unwrap().iter().all(|(k, v)| b.get(k) == Some(v)));
    assert!(ok, "no {path} carrying {want}; sent {got:?}");
}

#[test]
fn a_backup_restores_and_deletes_by_its_own_name() {
    let probe = Stub::start();
    let mut rp = replay();
    let s = page(&probe, "system/backups", &mut rp);
    let tag = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag.starts_with("sys:backup-restore:")).expect("a backup is listed").tag.clone();
    let name = tag.trim_start_matches("sys:backup-restore:").to_string();
    has(&sent("system/backups", &[&tag, &tag]), "/api/backup/restore", json!({ "name": name }));
    let del = format!("sys:backup-delete:{name}");
    has(&sent("system/backups", &[&del, &del]), "/api/backup/delete", json!({ "name": name }));
}

#[test]
fn the_control_pin_is_set_from_the_painted_keypad() {
    let digits = |d: &str| d.chars().map(|c| format!("set:sec:pin:{c}")).collect::<Vec<_>>();
    let mut tags = vec!["set:sec:set-pin".to_string()];
    tags.extend(digits("2468"));
    tags.push("set:sec:pin:next".into());
    tags.extend(digits("2468"));
    tags.push("set:sec:pin:submit".into());
    let refs: Vec<&str> = tags.iter().map(String::as_str).collect();
    has(&sent("control/sec", &refs), "/api/lock/set", json!({ "pin": "2468" }));
    // A mismatch is refused on the device and nothing is sent.
    let n = refs.len();
    let mut wrong = refs.clone();
    wrong[n - 2] = "set:sec:pin:9";
    assert!(sent("control/sec", &wrong).is_empty());
}

#[test]
fn a_person_is_removed_and_their_work_handed_over_or_left() {
    let to = ["ui:person:p-a", "set:people:remove:p-a", "set:people:confirm-remove:p-a:p-b"];
    has(&sent("control/people", &to), "/api/household/people", json!({ "op": "delete", "id": "p-a", "resolution": "reassign", "reassignTo": "p-b" }));
    let none = ["ui:person:p-a", "set:people:remove:p-a", "set:people:confirm-remove:p-a"];
    has(&sent("control/people", &none), "/api/household/people", json!({ "op": "delete", "id": "p-a", "resolution": "unassign", "reassignTo": "" }));
}

#[test]
fn a_person_with_private_messages_is_archived_instead_of_removed() {
    let stub = Stub::with(|r| r["/api/household/people"]["people"][0]["impact"]["messages"] = json!(3));
    let got = sent_by(stub, "control/people", &["ui:person:p-a", "set:people:remove:p-a", "set:people:confirm-archive:p-a"]);
    has(&got, "/api/household/people", json!({ "op": "archive", "id": "p-a" }));
}

#[test]
fn an_app_button_can_be_pointed_at_another_list() {
    has(&sent("control/lists", &["set:todo:map:todo:local-grocery"]), "/api/todo/map", json!({ "todo": "local-grocery" }));
}

#[test]
fn either_side_of_a_calendar_conflict_can_win() {
    for winner in ["remote", "dashboard"] {
        let mut source = String::new();
        let stub = Stub::with(|r| {
            let p = &mut r["/api/calendars/manage"]["privateCalendars"]["selected"][0];
            assert!(p.is_object(), "the fixture has a connected calendar");
            p["sync"] = json!("conflict");
            p["deleteAllowed"] = json!(true);
            source = p["source"].as_str().unwrap().to_string();
        });
        let t = format!("cal:presolve:{source}:{winner}");
        has(&sent_by(stub, "calendars/cals", &[&t, &t]), "/api/calendars/private/resolve", json!({ "source": source, "winner": winner }));
    }
}

#[test]
fn sleep_times_step_by_the_half_hour_and_by_the_minute() {
    has(&sent("display/screen", &["scr:step:off:30"]), "/api/settings", json!({ "displaySleepOff": "23:00" }));
    has(&sent("display/screen", &["scr:off-time", "scr:step:off:-1"]), "/api/settings", json!({ "displaySleepOff": "22:29" }));
    // Midnight wraps instead of stopping.
    has(&sent("display/screen", &["scr:step:off:30", "scr:step:off:30", "scr:step:off:30"]), "/api/settings", json!({ "displaySleepOff": "00:00" }));
}

#[test]
fn every_theme_group_opens_and_a_pick_applies() {
    let got = sent("display/theme", &["ui:group:Seasonal", "theme:pick:halloween", "theme:act:0"]);
    has(&got, "/api/theme", json!({ "name": "halloween" }));
}

#[test]
fn a_two_tap_action_waits_for_the_second_tap() {
    let cases = [
        ("system/power", "sys:power-off", "/api/poweroff"),
        ("system/power", "sys:power-reboot", "/api/reboot"),
        ("display/maps", "map:clear-all", "/api/maps/clear"),
        ("display/maps", "map:clear-tiles", "/api/maps/clear"),
        ("calendars/data", "cal:cache:clear", "/api/cache/rebuild"),
        ("content/msgs", "msg:del:1", "/api/compliments/delete"),
        ("content/dates", "msg:bday-del:1", "/api/birthdays/delete"),
        ("content/builtins", "msg:hide-all", "/api/compliments/defaults/remove-all"),
    ];
    for (path, tag, route) in cases {
        assert!(sent(path, &[tag]).is_empty(), "{tag} acted on the first tap");
        assert!(sent(path, &[tag, tag]).iter().any(|(p, _)| p == route), "{tag} did not act on the second tap");
    }
}

#[test]
fn an_armed_button_lets_go_after_five_seconds_or_another_tap() {
    let (stub, mut rp) = (Stub::start(), replay());
    let mut s = page(&stub, "system/power", &mut rp);
    let n = stub.posts().len();
    tap_tag_at(&mut s, &mut rp, "sys:power-off", NOW);
    tap_tag_at(&mut s, &mut rp, "sys:power-off", NOW + 5_001); // too late: this arms it again
    tap_tag_at(&mut s, &mut rp, "sys:power-reboot", NOW + 5_100); // another button takes over
    tap_tag_at(&mut s, &mut rp, "sys:power-off", NOW + 5_200);
    assert_eq!(stub.posts().len(), n, "nothing was confirmed");
    // Left alone, the button goes back to its own label.
    s.tick_control(NOW + 5_200 + 5_001, &mut rp);
    assert!(s.control.as_ref().unwrap().ui.armed.is_none());
}

/// The painter shows a second-tap label exactly where the gate holds the first tap back.
#[test]
fn painted_confirms_and_the_gate_agree() {
    for (t, want) in [("sys:update-run", true), ("cal:appout:chores:0", true), ("cal:appout:chores:1", false), ("cal:toggle:/calendars/a.ics", false), ("cal:pedit:x:1", true), ("hsc:remove:payday", true), ("msg:feed-del:4", true), ("sys:backup-create", false)] {
        assert_eq!(needs(t), want, "{t}");
    }
}

#[test]
fn text_choices_write_the_selected_target_only() {
    let got = sent("display/type", &["typ:target:1", "typ:size:4"]);
    has(&got, "/api/settings", json!({ "clockTextSize": 2, "calendarTextSize": 0 }));
    let got = sent("display/type", &["typ:target:1", "typ:font:4"]);
    has(&got, "/api/settings", json!({ "clockTextFont": "mono", "calendarTextFont": "default" }));
}

/// The nested alerts object is saved whole, so flipping the switch cannot lose the severity.
#[test]
fn the_alert_switch_keeps_the_settings_beside_it() {
    let stub = Stub::with(|r| r["/config/settings.json"]["weatherAlerts"] = json!({ "enabled": true, "refreshMinutes": 5, "minSeverity": "moderate" }));
    let got = sent_by(stub, "display/wx", &["wx:monitor", "wx:monitor"]);
    let sent: Vec<_> = got.iter().filter(|(p, _)| p == "/api/settings").map(|(_, b)| &b["weatherAlerts"]).collect();
    assert_eq!(sent.len(), 2, "{got:?}");
    assert_eq!((&sent[0]["enabled"], &sent[1]["enabled"]), (&json!(false), &json!(true)));
    assert!(sent.iter().all(|a| a["minSeverity"] == "moderate"), "{sent:?}");
}

/// Add and Create open the keyboard first, then submit what was typed into their own field.
#[test]
fn a_name_is_typed_and_added_with_the_button_beside_it() {
    let type_ab = ["osk:key:a", "osk:key:b"];
    for (path, field, button, route, body) in [
        ("control/people", "osk:people:add", "set:people:add", "/api/household/people", json!({ "op": "add", "name": "Ab" })),
        ("control/lists", "osk:todo:new", "set:todo:create", "/api/todo/lists", json!({ "displayName": "Ab" })),
    ] {
        for opener in [field, button] {
            let got = sent(path, &[opener, type_ab[0], type_ab[1], button]);
            assert!(got.iter().any(|(p, b)| p.starts_with(route) && body.as_object().unwrap().iter().all(|(k, v)| b.get(k) == Some(v))), "{opener}: {got:?}");
        }
        assert!(sent(path, &[button]).is_empty(), "nothing is sent without a name");
    }
}
