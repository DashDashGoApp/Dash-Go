//! Display: icons and decor, text and clock, screen and sleep.
use super::kit::{Cx, MONO, SANS};
use super::rows::{btn, opt, row, switch, Ctl, Row};
use crate::data::model::Settings;
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_disp_type as typ;
use crate::scene_build::control_disp_visual::{DECOR, ICONS};

fn settings<'a>(cx: &mut Cx<'_, '_>, s: &ControlSpec<'a>) -> Option<&'a Settings> {
    if s.settings.is_none() {
        cx.lead("Reading settings\u{2026}");
    }
    s.settings
}

pub(crate) fn visual(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Icons and d\u{e9}cor");
    let Some(st) = settings(cx, s) else { return };
    cx.group("Weather icons", "");
    let cols = if cx.sm { 3 } else { 5 };
    let w = (cx.w - 10.0 * (cols - 1) as f64) / cols as f64;
    let ink = cx.ink.clone();
    for (i, (key, label, _)) in ICONS.iter().enumerate() {
        let on = st.weather_icon_style() == *key;
        let r = [cx.x + (i % cols) as f64 * (w + 10.0), cx.y + (i / cols) as f64 * 122.0, w, 112.0];
        cx.bx(r, if on { &ink.sel } else { &ink.card }, if on { &ink.accent } else { &ink.soft }, if on { 2.0 } else { 1.0 }, 12.0);
        let style = crate::scene_build::icons::Style::parse(key);
        let iw = 38.0;
        let x0 = r[0] + (w - 3.0 * iw - 16.0) / 2.0;
        for (k, code) in [0u16, 61, 95].into_iter().enumerate() {
            cx.svg([x0 + k as f64 * (iw + 8.0), r[1] + 16.0, iw, iw], &crate::scene_build::icons::svg_style(code, iw as f32, style));
        }
        cx.mid(SANS, [r[0] + 6.0, r[1] + 68.0, w - 12.0, 28.0], label, 15.0, 600, &ink.fg);
        cx.hit(r, &format!("vis:icon:{key}"));
    }
    cx.y += ICONS.len().div_ceil(cols) as f64 * 122.0 - 10.0;
    cx.group("Seasonal d\u{e9}cor", "Drawn only where it never covers an event");
    let cur = st.raw.get("seasonalDecor").and_then(|v| v.as_str()).filter(|v| DECOR.iter().any(|d| d.0 == *v)).unwrap_or("subtle");
    let opts = DECOR.iter().map(|(k, l, _)| opt(l, format!("vis:decor:{k}"), *k == cur)).collect();
    let note = DECOR.iter().find(|d| d.0 == cur).map_or("", |d| d.2);
    cx.rows(vec![row("Amount", note, vec![Ctl::Seg { opts, fill: false }])]);
    cx.gap(12.0);
    let every = match cur { "standard" => 2, "subtle" => 4, _ => usize::MAX };
    cx.days([cx.x, cx.y, cx.w, 164.0], 3, 7, |i| (i == 9, if i % every == every / 2 && every < 9 { "tree" } else { "" }));
    cx.gap(164.0);
}

pub(crate) fn text(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Text and clock");
    let Some(st) = settings(cx, s) else { return };
    let i = s.display.map_or(0, |d| d.target).min(typ::TARGETS.len() - 1);
    let t = &typ::TARGETS[i];
    cx.group("Text", "Pick an area, then adjust it");
    let opts = typ::TARGETS.iter().enumerate().map(|(k, t)| opt(t.label, format!("typ:target:{k}"), k == i)).collect();
    cx.flow(&[Ctl::Seg { opts, fill: true }]);
    cx.gap(12.0);
    let (size, weight, font) = (typ::num_of(st, t.keys.0), typ::num_of(st, t.keys.1), typ::font_of(st, t.keys.2));
    sample(cx, i, size, weight, font);
    cx.gap(14.0);
    let pick = |kind: &str, list: &[(f64, &str)], v: f64| list.iter().enumerate().map(|(k, (x, l))| opt(l, format!("typ:{kind}:{k}"), *x == v)).collect::<Vec<_>>();
    let fonts = typ::FONTS.iter().enumerate().map(|(k, f)| opt(f.1, format!("typ:font:{k}"), typ::FONT_KEYS[k] == font)).collect();
    for (label, opts) in [("Size", pick("size", t.sizes, size)), ("Weight", pick("weight", t.weights, weight)), ("Font", fonts)] {
        cx.choice(label, opts);
    }
    cx.group("Clock and units", "");
    let two = |a: &str, b: &str, second: bool, tag: &str| {
        // The server call is a toggle, so the half that is already chosen must not send it.
        let t = |on: bool| if on { "ui:noop".to_string() } else { tag.to_string() };
        Ctl::Seg { opts: vec![opt(a, t(!second), !second), opt(b, t(second), second)], fill: false }
    };
    cx.rows(vec![
        row("Time format", "", vec![two("12-hour", "24-hour", st.clock24, "typ:clock:0")]),
        row("Temperature", "", vec![two("\u{b0}F", "\u{b0}C", st.temp_unit == "celsius", "typ:clock:1")]),
        row("Show seconds", "", vec![switch(st.show_seconds, "typ:clock:2")]),
    ]);
}

/// The chosen area's own kind of text, at the chosen size, weight and face.
fn sample(cx: &mut Cx<'_, '_>, area: usize, size: f64, weight: f64, font: &str) {
    let ink = cx.ink.clone();
    let (text, base, by) = [("Library books due \u{b7} 4:00 PM", 18.0, 1.0), ("10:24", 46.0, 2.0), ("41\u{b0} Partly cloudy", 22.0, 1.0), ("Recycling goes out tonight.", 30.0, 1.5)][area];
    use crate::render::fontpresets::{area_stack, Area};
    let fam = area_stack([Area::Calendar, Area::Clock, Area::WeatherDisplay, Area::Message][area], Some(font), "default");
    cx.bx([cx.x, cx.y, cx.w, 96.0], &ink.raise, &ink.soft, 1.0, 12.0);
    cx.mid(fam, [cx.x + 14.0, cx.y, cx.w - 28.0, 96.0], text, base + size * by, weight as u32, &ink.fg);
    cx.gap(96.0);
}

pub(crate) fn screen(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Screen and sleep");
    let Some(st) = settings(cx, s) else { return };
    let flag = |k: &str, d: bool| st.raw.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
    let time = |k: &str, d: &str| st.raw.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).unwrap_or(d).to_string();
    let sleep = flag("displaySleepEnabled", false);
    let (off, on) = (time("displaySleepOff", "22:30"), time("displaySleepOn", "06:00"));
    let (a, b) = (minutes(&off), minutes(&on));
    let hours = (b - a).rem_euclid(1440.0) / 60.0;
    let note = if sleep { format!("Off for {} hours a night", (hours * 10.0).round() / 10.0) } else { "The screen stays on".into() };
    cx.group("Sleep schedule", "");
    let mut rows = vec![
        row("Turn the screen off overnight", note, vec![switch(sleep, "scr:sched")]),
        Row::Draw(88.0, Box::new(move |cx, r| timeline(cx, r, a, b, sleep))),
    ];
    for (title, v, k, key) in [("Screen off at", &off, "off", "displaySleepOff"), ("Screen on at", &on, "on", "displaySleepOn")] {
        let step = |by: i64, shown: String, edit: Option<String>| Ctl::Step { value: shown, less: Some(format!("scr:step:{k}:-{by}")), more: Some(format!("scr:step:{k}:{by}")), edit };
        let open = s.time_edit == Some(key);
        rows.push(row(title, if open { "" } else { "Tap the time to set it exactly" }, vec![step(30, v.clone(), Some(format!("scr:{k}-time")))]));
        if open {
            let (h, m) = v.split_once(':').unwrap_or(("0", "0"));
            rows.push(Row::Sub(vec![Ctl::Text("Hour".into()), step(60, h.into(), None), Ctl::Text("Minute".into()), step(1, m.into(), None), btn("Done", "scr:cancel").primary()]));
        }
    }
    cx.rows(rows);
    cx.group("Now", "");
    cx.rows(vec![
        row("Dim after sunset", "Darkens the dashboard background", vec![switch(flag("nightDimEnabled", true), "scr:night")]),
        row("Screen", "The dashboard keeps running while the screen is off. Touch wakes it.", vec![btn("Turn off now", "scr:off").icon("moon"), btn("Wake", "scr:on").quiet()]),
    ]);
}

fn minutes(t: &str) -> f64 {
    let (h, m) = t.split_once(':').unwrap_or(("0", "0"));
    h.parse::<f64>().unwrap_or(0.0) * 60.0 + m.parse::<f64>().unwrap_or(0.0)
}

/// Midnight to midnight, with the hours the screen sleeps marked.
fn timeline(cx: &mut Cx<'_, '_>, r: [f64; 4], off: f64, on: f64, live: bool) {
    let ink = cx.ink.clone();
    let y = r[1] + 12.0;
    cx.bx([r[0], y, r[2], 40.0], &ink.raise, &ink.soft, 1.0, 10.0);
    let spans = if on < off { vec![(off, 1440.0), (0.0, on)] } else { vec![(off, on)] };
    for (a, b) in spans.into_iter().filter(|(a, b)| b > a) {
        let (x, w) = (r[0] + 1.0 + (r[2] - 2.0) * a / 1440.0, (r[2] - 2.0) * (b - a) / 1440.0);
        cx.bx([x, y + 1.0, w, 38.0], if live { &ink.sel } else { &ink.card }, if live { &ink.accent } else { &ink.line }, 1.0, 8.0);
    }
    for (i, l) in ["00", "06", "12", "18", "24"].iter().enumerate() {
        let tw = cx.tw_in(l, MONO, 13.0, 500);
        cx.text_in(MONO, r[0] + (r[2] - tw) * i as f64 / 4.0, y + 45.0, tw + 1.0, 18.0, l, 13.0, 500, &ink.dim);
    }
}
