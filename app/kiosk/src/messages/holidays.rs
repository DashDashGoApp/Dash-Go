//! `holidays` — which calendar events make a holiday-gated message eligible right now, and
//! how much of the rotation a holiday day takes (`app/ui/js/messages-holidays.js`).
//! Calendar events are the only source of truth: no date table, no guessed observance.

use serde_json::Value;

use super::item::MessageItem;
use super::jsval::*;
use crate::time::tz::Zone;

/// `HOLIDAY_LAYER_SOURCES` (`messages-holidays.js:5-9`) — first needle found in the
/// calendar url wins, so the order is load-bearing.
pub const HOLIDAY_LAYER_SOURCES: [(&str, &str); 6] = [
    ("jewish-holidays.", "jewish"),
    ("islamic-holidays.", "islamic"),
    ("christian-holidays.", "christian"),
    ("orthodox-holidays.", "orthodox"),
    ("hindu-holidays.", "hindu"),
    ("holidays.", "civil"),
];

/// The layers an explicit `cal.holidayLayer` / `cal.layer` is allowed to name (:16).
const EXPLICIT_LAYERS: [&str; 7] =
    ["civil", "jewish", "islamic", "christian", "orthodox", "hindu", "general"];

/// `holidayLayerForEvent` (:13-20). `""` means the event contributes no greeting.
pub fn holiday_layer_for_event(ev: &Value) -> String {
    if !ev.is_object() {
        return String::new();
    }
    let cal_missing = Value::Null;
    let cal: &Value = match ev.get("cal") {
        Some(c) if c.is_object() => c,
        _ => &cal_missing,
    };
    let cal_layer = cal.get("holidayLayer").cloned().unwrap_or(Value::Null);
    let explicit = holiday_text_key(&if truthy(&cal_layer) {
        cal_layer
    } else {
        cal.get("layer").cloned().unwrap_or(Value::Null)
    });
    if EXPLICIT_LAYERS.contains(&explicit.as_str()) {
        return explicit;
    }
    let cal_url = cal.get("url").cloned().unwrap_or(Value::Null);
    let ev_url = ev.get("calUrl").cloned().unwrap_or(Value::Null);
    let source = lower_trimmed(&if truthy(&cal_url) {
        cal_url
    } else if truthy(&ev_url) {
        ev_url
    } else {
        Value::Null
    });
    for (needle, layer) in HOLIDAY_LAYER_SOURCES {
        if source.contains(needle) {
            return layer.to_string();
        }
    }
    let tag = holiday_text_key(&cal.get("tag").cloned().unwrap_or(Value::Null));
    let name = holiday_text_key(&cal.get("name").cloned().unwrap_or(Value::Null));
    if tag == "holiday" || name.contains("holiday") { "general".to_string() } else { String::new() }
}

/// `new Date(ev.start)`: the kiosk's calendar model carries integer epoch ms, so numbers
/// (and the recorder's numeric-ms string token) are supported; anything else is `NaN`,
/// which `holidayEventIsToday` rejects.
fn event_start_ms(ev: &Value) -> Option<f64> {
    match ev.get("start") {
        Some(v) if v.is_number() => v.as_f64(),
        Some(v @ Value::String(_)) => Some(to_number(v)),
        _ => None,
    }
}

/// `holidayEventIsToday` (:21-25) — same local civil date, not the same instant.
fn holiday_event_is_today(ev: &Value, now_ms: f64, zone: &Zone) -> bool {
    if !ev.is_object() {
        return false;
    }
    let title = ev.get("title").cloned().unwrap_or(Value::Null);
    if !truthy(&title) || holiday_layer_for_event(ev).is_empty() {
        return false;
    }
    let Some(start_ms) = event_start_ms(ev) else { return false };
    if start_ms.is_nan() {
        return false;
    }
    let a = zone.local(start_ms as i64);
    let b = zone.local(now_ms as i64);
    a.year == b.year && a.month == b.month && a.day == b.day
}

/// One greeting context: an event title plus every layer that reported it today.
#[derive(Clone, Debug, PartialEq)]
pub struct HolidayContext {
    pub name: String,
    pub key: String,
    pub layers: Vec<String>,
}

/// `holidayContextsForEvents` (:26-37): first-seen title order, layers appended as met.
pub fn holiday_contexts_for_events(events: &[Value], now_ms: f64, zone: &Zone) -> Vec<HolidayContext> {
    let mut found: Vec<HolidayContext> = Vec::new();
    for ev in events {
        if !holiday_event_is_today(ev, now_ms, zone) {
            continue;
        }
        let title = ev.get("title").cloned().unwrap_or(Value::Null);
        let title_str = to_string(&title);
        let name = trim_js(&title_str);
        let key = holiday_text_key(&title);
        if key.is_empty() {
            continue;
        }
        let layer = holiday_layer_for_event(ev);
        match found.iter_mut().find(|c| c.key == key) {
            Some(ctx) => {
                if !ctx.layers.contains(&layer) {
                    ctx.layers.push(layer);
                }
            }
            None => found.push(HolidayContext { name: name.to_string(), key, layers: vec![layer] }),
        }
    }
    found
}

/// `holidayContextMatches` (:39-43): an entry with no layer/name selectors matches any
/// context of its kind.
fn holiday_context_matches(entry: &MessageItem, ctx: &HolidayContext) -> bool {
    let layers_ok = entry.holiday_layers.is_empty()
        || entry.holiday_layers.iter().any(|l| ctx.layers.iter().any(|c| c == l));
    let names_ok = entry.holiday_names.is_empty()
        || entry.holiday_names.iter().any(|n| n == &ctx.key);
    layers_ok && names_ok
}

/// `holidayEntryMatches` (:44-51): non-holiday entries always pass; a holiday entry needs a
/// context today, `holidayOverlap: true` needs more than one, `false` opts out of overlaps.
pub fn holiday_entry_matches(entry: &MessageItem, contexts: &[HolidayContext]) -> bool {
    if !entry.holiday {
        return true;
    }
    if contexts.is_empty() {
        return false;
    }
    let overlap = contexts.len() > 1;
    if entry.holiday_overlap == Some(true) {
        return overlap;
    }
    if entry.holiday_overlap == Some(false) && overlap {
        return false;
    }
    contexts.iter().any(|ctx| holiday_context_matches(entry, ctx))
}

/// `holidayDisplayName` (:52-57) — what `%holiday%` becomes.
pub fn holiday_display_name(contexts: &[HolidayContext]) -> String {
    match contexts.len() {
        0 => String::new(),
        1 => contexts[0].name.clone(),
        2 => format!("{} and {}", contexts[0].name, contexts[1].name),
        n => {
            let head: Vec<&str> = contexts[..n - 1].iter().map(|c| c.name.as_str()).collect();
            format!("{}, and {}", head.join(", "), contexts[n - 1].name)
        }
    }
}

/// `applyHolidayMessageShare` (:58-67): holiday greetings get 40% of the rotation weight
/// (60% when a curated `holidayMajor` entry is eligible) instead of whatever raw weights
/// they carry. Mutates the holiday entries' weights in place; order is preserved.
pub fn apply_holiday_message_share(entries: &mut [MessageItem]) {
    let holiday_n = entries.iter().filter(|i| i.holiday).count();
    if holiday_n == 0 || holiday_n == entries.len() {
        return;
    }
    let normal_weight: f64 = entries
        .iter()
        .filter(|i| !i.holiday)
        .fold(0.0, |s, i| s + 0.01f64.max(or_one(i.weight)));
    let holiday_weight: f64 = entries
        .iter()
        .filter(|i| i.holiday)
        .fold(0.0, |s, i| s + 0.01f64.max(or_one(i.weight)));
    if !(normal_weight > 0.0 && holiday_weight > 0.0) {
        return;
    }
    let major = entries.iter().any(|i| i.holiday && i.holiday_major);
    let target = if major { 0.60 } else { 0.40 };
    let scale = target * normal_weight / ((1.0 - target) * holiday_weight);
    for item in entries.iter_mut().filter(|i| i.holiday) {
        item.weight = 0.01f64.max(or_one(item.weight) * scale);
    }
}
