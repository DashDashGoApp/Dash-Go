//! Settings: the PIN, location and lists.
use serde_json::Value;

use super::ctls::GAP;
use super::kit::{Cx, SANS};
use super::rows::{btn, opt, row, switch, Ctl, Lead, Opt, Row, Tone};
use crate::data::control_pin::{pin_digits, PinMode};
use crate::data::settings_page as api;
use crate::kiosk::apps::control_pages::control_sec_acts::PinForm;
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_set::SettingsView;

fn view<'a>(s: &ControlSpec<'a>) -> Option<&'a SettingsView<'a>> {
    s.settings_page
}

fn t<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn security(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    if let Some(f) = view(s).and_then(|v| v.pin) {
        return pin_form(cx, f);
    }
    cx.h2("PIN and lock");
    let Some(d) = view(s).and_then(|v| v.security) else {
        cx.lead("Reading the PIN settings\u{2026}");
        return;
    };
    if d.get("available").and_then(Value::as_bool) == Some(false) {
        let e = if t(d, "error").is_empty() { "The local PIN configuration cannot be read. Use the documented local recovery flag, then restart the dashboard control server." } else { t(d, "error") };
        cx.banner(Tone::Bad, "bad", "PIN protection is unavailable", e, &[]);
        return;
    }
    let on = d.get("enabled").and_then(Value::as_bool) == Some(true);
    if !on {
        cx.banner(Tone::Quiet, "lock", "PIN is off", "Anyone at this screen can open Control and the saved chalkboard.", &[btn("Set a PIN", "set:sec:set-pin").primary().icon("lock")]);
        return;
    }
    cx.banner(Tone::Ok, "lock", "PIN is on", "Control settings and the saved chalkboard need it.", &[btn("Lock now", "set:sec:lock-now").icon("lock")]);
    cx.group("Ask for the PIN again after", "Shorter is safer, longer is easier");
    timing(cx, d);
    cx.group("PIN", "");
    cx.rows(vec![
        row("Change PIN", "", vec![btn("Change", "set:sec:change-pin").icon("edit")]),
        row("Remove PIN", "Anyone can then open Control", vec![btn("Remove", "set:sec:remove-pin").kind(super::rows::Kind::Danger)]),
    ]);
}

/// Every option on one line, from each open to until reboot.
fn timing(cx: &mut Cx<'_, '_>, d: &Value) {
    let mut opts: Vec<&Value> = d.get("options").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    // No number of seconds = lasts until the device restarts, the longest of all.
    let secs = |o: &Value| o.get("seconds").and_then(Value::as_f64).unwrap_or(f64::INFINITY);
    opts.sort_by(|a, b| secs(a).total_cmp(&secs(b)));
    if opts.is_empty() {
        cx.rows(vec![row("No timing choices were reported", "", vec![])]);
        return;
    }
    let ink = cx.ink.clone();
    let h = 90.0;
    cx.bx([cx.x, cx.y, cx.w, h], &ink.card, &ink.soft, 1.0, 12.0);
    let w = (cx.w - 12.0) / opts.len() as f64;
    let y = cx.y + 28.0;
    cx.fill([cx.x + 6.0 + w / 2.0, y - 1.0, cx.w - 12.0 - w, 2.0], &ink.line, 0.0);
    let px = if cx.sm { 13.0 } else { 15.0 };
    for (i, o) in opts.iter().enumerate() {
        let on = t(o, "value") == t(d, "timeout");
        let x = cx.x + 6.0 + i as f64 * w;
        let (fill, line) = if on { (&ink.accent, &ink.accent) } else { (&ink.bg, &ink.line) };
        cx.bx([x + w / 2.0 - 10.0, y - 10.0, 20.0, 20.0], fill, line, 2.0, 10.0);
        let label = if o.get("seconds").is_none_or(Value::is_null) { "Until reboot" } else { t(o, "label") };
        let ls = cx.lines(label, px, if on { 800 } else { 400 }, w - 6.0);
        for (k, l) in ls.iter().take(2).enumerate() {
            cx.mid(SANS, [x + 2.0, y + 18.0 + k as f64 * 18.0, w - 4.0, 18.0], l, px, if on { 800 } else { 400 }, if on { &ink.fg } else { &ink.dim });
        }
        cx.hit([x, cx.y, w, h], &format!("set:sec:timing:{}", t(o, "value")));
    }
    cx.gap(h);
}

fn pin_form(cx: &mut Cx<'_, '_>, f: &PinForm) {
    let ink = cx.ink.clone();
    cx.h2(match f.mode {
        PinMode::Set => "Set a PIN",
        PinMode::Change => "Change PIN",
        PinMode::Remove => "Remove PIN",
    });
    cx.lead(if f.mode == PinMode::Remove { "Enter the current PIN to turn it off." } else { "Choose 4 to 8 digits." });
    let last = f.active + 1 >= f.mode.fields().len();
    let (x, w, top) = (cx.x, cx.w, cx.y);
    let kw = 330.0f64.min(w);
    let fields = |cx: &mut Cx<'_, '_>| {
        for (i, key) in f.mode.fields().iter().enumerate() {
            let (label, v) = match *key {
                "currentPin" => ("Current PIN", &f.current_pin),
                "confirm" => ("New PIN again", &f.confirm),
                _ => ("New PIN", &f.pin),
            };
            cx.text(cx.x, cx.y, cx.w, 22.0, label, 16.0, 800, &ink.fg);
            let r = [cx.x, cx.y + 28.0, cx.w, 52.0];
            cx.bx(r, &ink.raise, if i == f.active { &ink.accent } else { &ink.line }, if i == f.active { 2.0 } else { 1.0 }, 10.0);
            let n = pin_digits(v).len();
            if n == 0 {
                cx.text(r[0] + 16.0, r[1], r[2] - 32.0, 52.0, "4 to 8 digits", 17.0, 400, &ink.dim);
            }
            for d in 0..n {
                cx.fill([r[0] + 18.0 + d as f64 * 22.0, r[1] + 20.0, 12.0, 12.0], &ink.fg, 6.0);
            }
            cx.hit(r, &format!("set:sec:pin:field:{key}"));
            cx.gap(94.0);
        }
        if !f.notice.is_empty() {
            let c = ink.sun.clone();
            cx.y += cx.para(cx.x, cx.y, cx.w, &f.notice, 15.0, 600, &c);
        }
    };
    let keys = |cx: &mut Cx<'_, '_>| {
        let (bw, bh) = ((kw - 2.0 * GAP) / 3.0, 60.0);
        let names = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "Clear", "0", ""];
        for (i, k) in names.iter().enumerate() {
            let (bx, by) = (cx.x + (i % 3) as f64 * (bw + GAP), cx.y + (i / 3) as f64 * (bh + GAP));
            let b = match *k {
                "Clear" => btn("Clear", "set:sec:pin:clear").quiet(),
                "" if last => btn(if f.mode == PinMode::Remove { "Remove" } else { "Save" }, "set:sec:pin:submit").primary(),
                "" => btn("Next", "set:sec:pin:next").primary(),
                d => btn(d, format!("set:sec:pin:{d}")),
            };
            cx.ctl(&b, bx, by, bw, bh);
        }
        cx.gap(4.0 * bh + 3.0 * GAP + 14.0);
        cx.flow(&[btn("Cancel", "set:sec:pin:cancel").quiet()]);
    };
    // Side by side when there is room, so the fields and the keys are never apart.
    let side = w >= kw + 300.0;
    let a = cx.col(x, if side { w - kw - 32.0 } else { w }, fields);
    cx.y = if side { top } else { a };
    let b = cx.col(if side { x + w - kw } else { x }, kw, keys);
    cx.y = a.max(b);
}

fn place(v: &Value) -> String {
    let n = |k: &str| v.get(k).and_then(Value::as_f64);
    match (n("lat"), n("lon")) {
        (Some(a), Some(b)) => format!("{a:.4}, {b:.4}"),
        _ => "Coordinates unavailable".into(),
    }
}

pub(crate) fn location(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    let Some(v) = view(s) else { return };
    if v.loc_editing {
        cx.h2("Change location");
        cx.gap(4.0);
        cx.field_row("osk:loc:search", v.search, "City name", vec![btn("Search", "set:loc:search").primary().icon("search"), btn("Cancel", "set:loc:cancel").quiet()]);
        cx.gap(14.0);
        let Some(list) = v.geo.and_then(|g| g.get("results")).and_then(Value::as_array) else { return };
        if list.is_empty() {
            cx.rows(vec![row("No place matched", "Try the city and state, or a nearby larger city.", vec![])]);
            return;
        }
        let one = |(i, m): (usize, &Value)| {
            let name = [t(m, "label"), t(m, "city")].into_iter().find(|n| !n.is_empty()).unwrap_or("Location").to_string();
            row(name, place(m), vec![btn("Use this", format!("set:loc:use:{i}")).primary().icon("ok")]).lead(Lead::Icon("pin"))
        };
        cx.rows(list.iter().enumerate().map(one).collect());
        return;
    }
    cx.h2("Location");
    let Some(d) = v.location else {
        cx.lead("Reading the location\u{2026}");
        return;
    };
    map(cx, s);
    let name = [t(d, "locationName"), t(d, "city")].into_iter().find(|n| !n.is_empty()).unwrap_or("Configured location").to_string();
    cx.rows(vec![row(name, format!("{}. Used for weather, moon phases and sunset", place(d)), vec![btn("Change location", "set:loc:edit").primary().icon("search")])]);
}

fn map(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    let ink = cx.ink.clone();
    let r = [cx.x, cx.y, cx.w, if cx.sm { 218.0 } else { 360.0 }];
    cx.bx(r, &ink.raise, &ink.soft, 1.0, 12.0);
    match &s.ui.map.img {
        Some(Some(px)) => {
            // Cover the box, keeping the place in the middle.
            let (iw, ih) = (px.width() as f64, px.height() as f64);
            let k = ((r[2] - 2.0) / iw).max((r[3] - 2.0) / ih);
            let at = [r[0] + (r[2] - iw * k) / 2.0, r[1] + (r[3] - ih * k) / 2.0, iw * k, ih * k];
            cx.p.b.push_clip([r[0] + 1.0, r[1] + 1.0, r[2] - 2.0, r[3] - 2.0]);
            cx.p.b.push_img(at, px.clone(), "cx-locmap");
            cx.p.b.pop_clip();
        }
        other => {
            let msg = if other.is_some() { "The map could not be loaded" } else { "Loading the map\u{2026}" };
            cx.icon("pin", r[0] + r[2] / 2.0 - 20.0, r[1] + r[3] / 2.0 - 38.0, 40.0, &ink.accent);
            cx.mid(SANS, [r[0], r[1] + r[3] / 2.0 + 10.0, r[2], 24.0], msg, 15.0, 400, &ink.dim);
        }
    }
    cx.gap(r[3] + 12.0);
}

pub(crate) fn lists(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Lists");
    let Some(d) = view(s).and_then(|v| v.todo) else {
        cx.lead("Reading lists\u{2026}");
        return;
    };
    let on = d.get("dashboardDock").and_then(Value::as_bool) == Some(true);
    let (todo, grocery) = api::dock_slots(d);
    cx.group("Bottom Lists bar", "");
    cx.rows(vec![
        row("Show the Lists bar", "Appears at the bottom of the dashboard when a list has open items", vec![switch(on, if on { "set:todo:dock:off" } else { "set:todo:dock:on" })]),
        row("Include To Do", "", vec![switch(todo, "set:todo:slot:todo")]),
        row("Include Grocery", "", vec![switch(grocery, "set:todo:slot:grocery")]),
    ]);
    cx.group("What the app buttons open", "Changing this does not move any items");
    let all = d.get("lists").and_then(Value::as_array).cloned().unwrap_or_default();
    let pick = |slot: &str, or: &str| -> Vec<Opt> {
        let cur = d.get("map").map(|m| t(m, slot)).filter(|v| !v.is_empty()).unwrap_or(or);
        all.iter()
            .map(|l| {
                let (id, name) = (t(l, "id"), t(l, "displayName"));
                opt(if name.is_empty() { id } else { name }, if id == cur { "ui:noop".into() } else { format!("set:todo:map:{slot}:{id}") }, id == cur)
            })
            .collect()
    };
    let line = |title: &str, opts: Vec<Opt>| -> Vec<Row> {
        // A long set of lists gets a line of its own to wrap in.
        if opts.len() <= 3 { vec![row(title, "", vec![Ctl::Seg { opts, fill: false }])] } else { vec![row(title, "", vec![]), Row::Sub(vec![Ctl::Seg { opts, fill: true }])] }
    };
    let mut rows = line("To Do opens", pick("todo", "local-todo"));
    rows.extend(line("Grocery opens", pick("grocery", "local-grocery")));
    cx.rows(rows);
    cx.group("New list", "Lists stay on this dashboard");
    cx.field_row("osk:todo:new", "", "List name", vec![btn("Create list", "set:todo:create").icon("plus")]);
    let old = d.get("archives").and_then(Value::as_array).map_or(0, |a| a.len());
    if old > 0 {
        cx.group("Previous lists", "");
        cx.rows(vec![row(format!("{old} saved cop{}", if old == 1 { "y" } else { "ies" }), "Read-only, on this dashboard only, and removed by themselves 90 days after the move.", vec![])]);
    }
}
