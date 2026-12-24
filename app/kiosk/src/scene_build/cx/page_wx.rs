//! Display: weather sources and alerts, and the saved event maps.
use super::kit::Cx;
use super::rows::{btn, chip, opt, row, switch, Ctl, Row, Tone};
use crate::data::control_api::age_label;
use crate::data::display_api::{fmt_bytes, num, MapCache, WxSource};
use crate::scene_build::control::ControlSpec;

/// JS truthiness, which is how these keys have always been read.
fn truthy(s: &ControlSpec, key: &str) -> bool {
    match s.settings.and_then(|v| v.raw.get(key)) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(t)) => !t.is_empty(),
        Some(serde_json::Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => false,
    }
}

fn source<'r>(w: &WxSource) -> Row<'r> {
    let state = w.label_state();
    let tone = if w.ok && w.freshness != "stale" { Tone::Ok } else if w.ok || w.status == "skipped" { Tone::Quiet } else { Tone::Warn };
    row(w.name(), w.detail_bits().join(" \u{b7} "), vec![chip(state, tone)])
}

pub(crate) fn weather(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Weather and alerts");
    cx.group("Sources", "");
    let mut rows = match s.weather {
        None => vec![row("Checking weather sources\u{2026}", "", vec![])],
        Some(w) if w.sources.is_empty() => vec![row("No weather source has reported yet", "Refresh to ask again.", vec![])],
        Some(w) => w.sources.iter().map(source).collect(),
    };
    rows.push(Row::Sub(vec![btn("Refresh weather", "wx:refresh").icon("refresh")]));
    cx.rows(rows);
    let raw = |k: &str| s.settings.and_then(|v| v.raw.get(k));
    let watch = raw("weatherAlerts").and_then(|v| v.get("enabled")).and_then(|v| v.as_bool()).unwrap_or(true);
    let until = raw("alertsMutedUntil").and_then(|v| v.as_i64()).unwrap_or(0);
    let muted = until > s.now_ms;
    let banner = if muted {
        let l = crate::time::tz::Zone::load_default().local(until);
        format!("Hidden until {:02}:{:02}. Alerts are still checked.", l.hour, l.min)
    } else {
        "Shown on the dashboard when an alert is active".into()
    };
    cx.group("Alerts", "");
    cx.rows(vec![
        row("Watch for weather alerts", "Checks every five minutes", vec![switch(watch, "wx:monitor")]),
        row("Alert banner", banner, vec![btn(if muted { "Show again" } else { "Hide for 12 hours" }, "wx:mute"), btn("Preview", "wx:preview").quiet().icon("eye")]),
    ]);
    let expanded = s.settings.is_some_and(|v| v.weather_detail_mode == "expanded");
    cx.group("Detail", "");
    let detail = Ctl::Seg { opts: vec![opt("Standard", "wx:standard", !expanded), opt("Expanded", "wx:expanded", expanded)], fill: false };
    cx.rows(vec![
        row("Current weather", if expanded { "Adds UV index and air quality" } else { "Temperature and conditions" }, vec![detail]),
        row(
            "Allow a weather server on my home network",
            if truthy(s, "allowPrivateWxApi") { "On: a server at a home network address may be used" } else { "Off: only public HTTPS weather servers are accepted" },
            vec![switch(truthy(s, "allowPrivateWxApi"), "wx:private")],
        ),
    ]);
}

fn used(count: f64, max: Option<f64>) -> (Option<f64>, Tone) {
    let p = max.filter(|m| *m > 0.0).map(|m| count * 100.0 / m);
    (p, if p.is_some_and(|p| p >= 90.0) { Tone::Warn } else { Tone::Ok })
}

pub(crate) fn maps(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Event maps");
    cx.rows(vec![row(
        "Open maps from events",
        "Tap an event\u{2019}s location to open a full-screen map. Small previews always show.",
        vec![switch(truthy(s, "showInteractiveMaps"), "map:interactive")],
    )]);
    cx.group("Saved maps", "");
    let Some(m) = s.maps else {
        cx.rows(vec![row("Reading saved maps\u{2026}", "", vec![])]);
        return;
    };
    let of = |max: Option<f64>, bytes: f64, cap: f64| format!("of {} \u{b7} {} of {}", max.map_or("\u{2014}".into(), num), fmt_bytes(bytes), fmt_bytes(cap));
    let (ip, it) = used(m.image_count, m.image_max_files);
    let (tp, tt) = used(m.tile_count, m.tile_max_files);
    cx.meters(
        &[
            ("pin", "Event maps".into(), num(m.image_count), of(m.image_max_files, m.image_bytes, m.image_max_bytes), ip, it),
            ("box", "Map tiles".into(), num(m.tile_count), of(m.tile_max_files, m.tile_bytes, m.tile_max_bytes), tp, tt),
        ],
        2,
    );
    cx.gap(12.0);
    let state = if m.provider_error.is_empty() { chip("Working", Tone::Ok) } else { chip("Recent trouble", Tone::Warn) };
    let prepare = btn("Prepare upcoming maps", "map:prewarm").primary().off(m.prewarm_running);
    let mut rows = vec![row(if m.primary_label.is_empty() { "Map provider".into() } else { m.primary_label.clone() }, prepared(m, s.now_ms), vec![state, prepare])];
    if !m.provider_error.is_empty() {
        rows.push(row("Last provider error", m.provider_error.clone(), vec![]));
    }
    cx.rows(rows);
    cx.group("Clean up", "");
    cx.rows(vec![
        row("Remove expired files", "Safe at any time", vec![btn("Clean expired", "map:cleanup")]),
        row(
            "Delete saved maps",
            "They download again when needed",
            vec![
                btn("Event maps", "map:clear-images").danger("Tap again to clear"),
                btn("Tiles", "map:clear-tiles").danger("Tap again to clear"),
                btn("Everything", "map:clear-all").danger("Tap again to clear all"),
            ],
        ),
    ]);
    cx.gap(10.0);
    let open = s.mapcache_details_open;
    cx.flow(&[btn("Cache details", "map:details").quiet().icon(if open { "up" } else { "down" })]);
    if !open {
        return;
    }
    cx.gap(8.0);
    let mut kv = vec![
        ("Locations".to_string(), format!("{} of {}", num(m.image_location_count), m.image_max_locations.map_or("\u{2014}".into(), num))),
        ("Place lookups".into(), num(m.geocode_count)),
        ("Newest tile".into(), age_label(m.newest_tile, s.now_ms)),
        ("Oldest tile".into(), age_label(m.oldest_tile, s.now_ms)),
        ("Oldest event map".into(), age_label(m.oldest_image, s.now_ms)),
    ];
    kv.extend(m.style_counts.iter().map(|(k, v)| (format!("Style: {k}"), num(*v))));
    cx.rows(std::iter::once(Row::Pairs(kv)).chain(m.providers.iter().map(|p| row(p.line(), "", vec![]))).collect());
}

fn prepared(m: &MapCache, now_ms: i64) -> String {
    if m.prewarm_running {
        return "Preparing maps for upcoming events\u{2026}".into();
    }
    let Some(at) = m.prewarm_last_end else { return "Upcoming event maps have not been prepared yet".into() };
    let n = |k: &str, l: &str| m.last_result.as_ref().and_then(|r| r.get(k)).and_then(|v| v.as_f64()).map(|v| format!("{} {l}", num(v)));
    let did: Vec<String> = [("rendered", "made"), ("alreadyCached", "reused"), ("failed", "failed")].iter().filter_map(|(k, l)| n(k, l)).collect();
    let tail = if did.is_empty() { String::new() } else { format!(": {}", did.join(", ")) };
    format!("Last prepared {}{tail}", age_label(Some(at), now_ms))
}
