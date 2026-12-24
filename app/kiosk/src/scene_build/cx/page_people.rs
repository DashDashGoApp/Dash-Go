//! Settings > People: one row each; a tap opens that person's actions.
use serde_json::Value;

use super::kit::Cx;
use super::rows::{btn, chip, row, switch, Ctl, Kind, Lead, Row, Tone};
use crate::kiosk::apps::control_pages::control_people_acts::{PinField, PinForm};
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_set::SettingsView;

fn t<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn name(p: &Value) -> String {
    let n = t(p, "name").trim();
    if n.is_empty() { "Former household member".into() } else { n.into() }
}

fn active(p: &Value) -> bool {
    t(p, "state") == "active"
}

fn impact(p: &Value) -> String {
    let labels = [("routines", "routine"), ("chores", "chore"), ("maintenance", "maintenance task"), ("todo", "To Do item"), ("grocery", "Grocery item"), ("messages", "private message")];
    let n = |k: &str| p.pointer(&format!("/impact/{k}")).and_then(Value::as_i64).unwrap_or(0);
    let bits: Vec<String> = labels.iter().filter(|(k, _)| n(k) > 0).map(|(k, l)| format!("{} {l}{}", n(k), if n(k) == 1 { "" } else { "s" })).collect();
    if bits.is_empty() { "Nothing assigned".into() } else { bits.join(", ") }
}

pub(crate) fn people(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("People");
    let Some(v) = s.settings_page else { return };
    cx.field_row("osk:people:add", "", "Add someone by name", vec![btn("Add", "set:people:add").primary().icon("plus")]);
    cx.gap(14.0);
    let Some(list) = v.people.map(|d| d.get("people").and_then(Value::as_array).map_or(&[] as &[Value], |a| a.as_slice())) else {
        cx.lead("Reading people\u{2026}");
        return;
    };
    let mut rows = Vec::new();
    let order = list.iter().filter(|p| active(p)).chain(list.iter().filter(|p| !active(p)));
    for p in order {
        let open = s.ui.person == t(p, "id");
        let initial = name(p).chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        let state = if !active(p) {
            chip("Archived", Tone::Quiet)
        } else if PinForm::configured(p) {
            chip("Inbox PIN set", Tone::Ok)
        } else {
            chip("No inbox PIN", Tone::Quiet)
        };
        let tag = format!("ui:person:{}", t(p, "id"));
        rows.push(row(name(p), impact(p), vec![state, btn("", tag.clone()).quiet().icon(if open { "up" } else { "down" })]).lead(Lead::Avatar(initial)).tap(tag));
        if open {
            actions(v, p, list, &mut rows);
        }
    }
    if rows.is_empty() {
        rows.push(row("No one added yet", "Add the people who share chores, lists and messages.", vec![]));
    }
    cx.rows(rows);
    notifications(cx, list);
}

fn actions<'r>(v: &SettingsView, p: &Value, all: &[Value], rows: &mut Vec<Row<'r>>) {
    let id = t(p, "id").to_string();
    let cancel = |l: &str| btn(l, format!("set:people:cancel:{id}")).quiet();
    if let Some(f) = v.rename.filter(|f| f.id == id) {
        let (tag, value) = (format!("osk:people:rename:{id}"), f.value.clone());
        rows.push(Row::Draw(76.0, Box::new(move |cx, r| cx.field([r[0], r[1] + 12.0, r[2], 52.0], &tag, &value, "Name"))));
        rows.push(Row::Sub(vec![btn("Save name", "pp:rename-save").primary().icon("ok"), btn("Cancel", "pp:cancel").quiet()]));
        return;
    }
    if let Some(f) = v.pin_form.filter(|f| f.id == id) {
        rows.push(row("Personal inbox PIN", "Protects this inbox on the shared screen. A forgotten PIN can be replaced here without losing messages.", vec![]));
        for (label, field, tag) in [("New PIN", PinField::Pin, "pp:edit:pin"), ("New PIN again", PinField::Confirm, "pp:edit:confirm")] {
            let n = f.value(field).chars().count();
            rows.push(row(label, if n > 0 { "\u{2022}".repeat(n) } else { "4 to 8 digits".into() }, vec![btn(if n > 0 { "Edit" } else { "Enter" }, tag)]));
        }
        if !f.notice.is_empty() && f.keypad.is_none() {
            rows.push(row(f.notice.clone(), "", vec![]));
        }
        rows.push(Row::Sub(vec![btn("Save PIN", "pp:pin-save").primary().icon("ok"), btn("Cancel", "pp:cancel").quiet()]));
        return;
    }
    match v.confirm.filter(|(_, who)| *who == id).map(|(k, _)| k) {
        Some("remove-pin") => {
            rows.push(row(format!("Remove the inbox PIN for {}?", name(p)), "Anyone at this screen can then open their inbox. This also ends an open inbox session.", vec![]));
            rows.push(Row::Sub(vec![btn("Remove inbox PIN", format!("set:people:confirm-pin-remove:{id}")).kind(Kind::Danger), cancel("Keep PIN")]));
            return;
        }
        Some("archive") => {
            rows.push(row(format!("Archive {}?", name(p)), "They stop appearing for new work. Their history and messages stay, and they can be restored.", vec![]));
            rows.push(Row::Sub(vec![btn("Archive", format!("set:people:confirm-archive:{id}")).kind(Kind::Danger), cancel("Cancel")]));
            return;
        }
        Some("remove") if p.pointer("/impact/messages").and_then(Value::as_i64).unwrap_or(0) > 0 => {
            rows.push(row(format!("{} has private messages", name(p)), "Archive them instead, so the inbox stays private and can be restored later.", vec![]));
            let archive = btn("Archive", format!("set:people:confirm-archive:{id}")).kind(Kind::Danger);
            rows.push(Row::Sub(if active(p) { vec![archive, cancel("Cancel")] } else { vec![cancel("OK")] }));
            return;
        }
        Some("remove") => {
            rows.push(row(format!("Remove {}?", name(p)), format!("This cannot be undone. Finished work stays in the history. Who takes over? {}.", impact(p)), vec![]));
            let mut acts: Vec<Ctl> = all.iter().filter(|q| active(q) && t(q, "id") != id).map(|q| btn(&format!("Give to {}", name(q)), format!("set:people:confirm-remove:{id}:{}", t(q, "id"))).kind(Kind::Danger)).collect();
            acts.push(btn("Leave unassigned", format!("set:people:confirm-remove:{id}")).kind(Kind::Danger));
            acts.push(cancel("Cancel"));
            rows.push(Row::Sub(acts));
            return;
        }
        _ => {}
    }
    let mut acts = vec![btn("Rename", format!("set:people:rename:{id}")).icon("edit")];
    if active(p) {
        let has = PinForm::configured(p);
        acts.push(btn(if has { "Change inbox PIN" } else { "Set inbox PIN" }, format!("set:people:pin:{id}")).icon("lock"));
        if has {
            acts.push(btn("Remove inbox PIN", format!("set:people:pin-remove:{id}")));
        }
        acts.push(btn("Archive", format!("set:people:archive:{id}")));
    } else {
        acts.push(btn("Restore", format!("set:people:restore:{id}")).primary());
    }
    acts.push(btn("Remove", format!("set:people:remove:{id}")).kind(Kind::Danger).icon("trash"));
    rows.push(Row::Sub(acts));
    let flag = |k: &str| p.pointer(&format!("/notifications/{k}")).and_then(Value::as_bool).unwrap_or(false);
    if !active(p) || !flag("routeConfigured") || !flag("deliveryEnabled") {
        return;
    }
    let sw = |k: &str| vec![switch(flag(k), format!("set:people:notif:{id}:{k}"))];
    rows.push(row("Urgent household alerts", "Sent to this person\u{2019}s phone", sw("urgentHousehold")));
    rows.push(row("Private messages", "Tells only this person", sw("privateMessages")));
    if flag("privateMessages") {
        rows.push(row("Show the message text", "It may appear on a lock screen or in the provider\u{2019}s history", sw("privatePreviews")));
    }
    let last = p.pointer("/notifications/lastState").and_then(Value::as_str).unwrap_or("");
    if !last.is_empty() {
        let at = p.pointer("/notifications/lastAt").and_then(Value::as_i64).filter(|v| *v > 0);
        let when = at.map(|a| format!(" \u{b7} {}", crate::scene_build::control_sys_update::fmt_dt(a * 1000))).unwrap_or_default();
        rows.push(row("Last delivery", format!("{}{when}", last.replace('-', " ")), vec![]));
    }
}

/// One note for the household instead of one per person.
fn notifications(cx: &mut Cx<'_, '_>, list: &[Value]) {
    let any = |k: &str| list.iter().any(|p| p.pointer(&format!("/notifications/{k}")).and_then(Value::as_bool) == Some(true));
    cx.group("Phone notifications", "");
    let (title, sub, c) = if !any("routeConfigured") {
        ("No delivery route is set up", "Inboxes still work on this screen. Add a route in the installer, under Notifications. Each person\u{2019}s switches appear once it exists. It can use an Apprise API server, Gotify, ntfy, IFTTT, or a JSON, form or XML address; Discord, email, Telegram, Slack and Pushover go through the Apprise API.", chip("Not set up", Tone::Quiet))
    } else if !any("deliveryEnabled") {
        ("Delivery is turned off", "A route is set up. Turn delivery on in the installer, under Notifications.", chip("Off", Tone::Warn))
    } else {
        ("Ready", "Open a person above to choose what reaches their phone.", chip("Ready", Tone::Ok))
    };
    cx.rows(vec![row(title, sub, vec![c])]);
}
