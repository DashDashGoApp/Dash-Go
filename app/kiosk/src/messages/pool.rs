//! `pool` — what the rotate step is choosing *from*: the `COMP_LIST` assembly
//! (`app/ui/js/messages-schedule.js:118-158`) and the per-moment eligibility filter
//! (`app/ui/js/messages-core.js:66-111`). Both are pure over the injected payloads,
//! calendar events and clock, so the recorder's `compList` and per-step pool are exactly
//! reproducible. No memo: the JS eligibility memo is a cache keyed by
//! (revision, bucket, day, holiday signature), which a pure function does not need.

use serde_json::{Map, Value, json};

use crate::time::tz::Zone;

use super::holidays::{
    apply_holiday_message_share, holiday_contexts_for_events, holiday_display_name,
    holiday_entry_matches,
};
use super::item::MessageItem;
use super::jsval::*;
use super::schedule::{active_scheduled_messages, active_temp_messages};

/// The four documents `loadCompliments` fetches, by the endpoint path the 1.5.26 UI uses:
/// `config/compliments.json`, `config/message-cache.json`, `config/temp-messages.json`,
/// `config/scheduled-messages.json` (`messages-schedule.js:118-124`).
#[derive(Clone, Copy, Debug)]
pub struct PoolPayloads<'a> {
    pub compliments: &'a Value,
    pub message_cache: &'a Value,
    pub temp_messages: &'a Value,
    pub scheduled_messages: &'a Value,
}

fn field<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&Value::Null)
}

fn array_of<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(|x| x.as_array()).map(|a| a.as_slice()).unwrap_or(&[])
}

/// `timeBucket` (`messages-core.js:10-18`) — local wall-clock hour buckets.
pub fn time_bucket(ms: f64, zone: &Zone) -> &'static str {
    match zone.local(ms as i64).hour {
        h if h < 4 => "latenight",
        h if h < 8 => "earlymorning",
        h if h < 12 => "morning",
        h if h < 17 => "afternoon",
        h if h < 21 => "evening",
        _ => "night",
    }
}

/// `String(m+1).padStart(2,"0") + "-" + String(d).padStart(2,"0")` (`messages-core.js:69`).
pub fn month_day_code(ms: f64, zone: &Zone) -> String {
    let l = zone.local(ms as i64);
    format!("{:02}-{:02}", l.month, l.day)
}

/// `defaultMessageKey` (`messages-schedule.js:97-100`).
pub fn default_message_key(v: &Value) -> String {
    let text = if v.is_object() { field(v, "text") } else { v };
    let s = if truthy(text) { to_string(text) } else { String::new() };
    norm_key(&s)
}

/// `defaultMessageAliases` (`messages-schedule.js:101-105`): the key plus any
/// `legacyKeys`, de-duplicated, empties dropped.
fn default_message_aliases(item: &Value) -> Vec<String> {
    let mut keys = vec![default_message_key(item)];
    for legacy in array_of(item, "legacyKeys") {
        keys.push(default_message_key(legacy));
    }
    let mut out: Vec<String> = Vec::new();
    for k in keys {
        if !k.is_empty() && !out.iter().any(|e| e == &k) {
            out.push(k);
        }
    }
    out
}

/// `defaultMessageIsRemoved` (`messages-schedule.js:106`).
fn default_message_is_removed(item: &Value, removed: &[String]) -> bool {
    default_message_aliases(item).iter().any(|k| removed.iter().any(|r| r == k))
}

/// `defaultMessageEdit` (`messages-schedule.js:107-110`): first alias with an object edit.
fn default_message_edit(item: &Value, edits: &Value) -> Value {
    for key in default_message_aliases(item) {
        if let Some(e) = edits.get(&key)
            && e.is_object() {
                return e.clone();
            }
    }
    Value::Object(Map::new())
}

/// `cleanFeedText` (`messages-schedule.js:89-95`): a feed item survives only if it has text,
/// is not a legacy `nsfw:` status line, and still has text after the prefix is stripped.
fn clean_feed_text(item: &Value) -> Option<Value> {
    if !truthy(field(item, "text")) {
        return None;
    }
    let nsfw = truthy(field(item, "nsfw"));
    let raw = to_string(field(item, "text"));
    if nsfw && legacy_nsfw_status_text(&raw) {
        return None;
    }
    let mut text = trim_js(&raw).to_string();
    if nsfw {
        text = trim_js(&strip_nsfw_prefix(&text)).to_string();
    }
    if text.is_empty() {
        return None;
    }
    let mut out = item.as_object().cloned().unwrap_or_else(Map::new);
    out.insert("text".to_string(), Value::String(text));
    Some(Value::Object(out))
}

/// `legacyNsfwStatusText` (`messages-schedule.js:84-87`): `nsfw:` followed by one of these
/// four legacy status sentences (case-insensitive, on trimmed text).
fn legacy_nsfw_status_text(text: &str) -> bool {
    const STATUS: [&str; 4] = [
        "adult humor source enabled",
        "this source is intentionally labeled",
        "adult joke fallback is local",
        "adult humor stays labeled",
    ];
    let lowered = trim_js(text).to_lowercase();
    let after = match lowered.strip_prefix("nsfw:") {
        Some(rest) => trim_js(rest),
        None => return false,
    };
    STATUS.iter().any(|p| after.starts_with(p))
}

/// `loadCompliments` (`messages-schedule.js:118-158`) minus the fetches, the
/// `lastMessageOK` staleness write and the memo bump: the list itself, in JS order
/// (temporaries, scheduled, customs, surviving defaults, feed, birthday list).
pub fn assemble_comp_list(p: &PoolPayloads, builtin: &Value, now_ms: f64, zone: &Zone) -> Vec<Value> {
    let mut out = active_temp_messages(p.temp_messages, now_ms);
    out.extend(active_scheduled_messages(p.scheduled_messages, now_ms, zone));
    out.extend(rest_values(p, builtin));
    out
}

/// The time-INDEPENDENT tail of the assembled list — customs, surviving defaults, feed items,
/// birthday entries (`loadCompliments`'s last four sources). It is a function of the two payload
/// documents alone (plus the compiled-in catalog), so FX42-3 caches its parsed form instead of
/// rebuilding it on every rotation (`messages/poolcache.rs`).
pub fn rest_values(p: &PoolPayloads, builtin: &Value) -> Vec<Value> {
    let payload = p.compliments;
    let msgs: &[Value] = array_of(payload, "messages");
    let cleared = payload.get("defaultsCleared").and_then(|x| x.as_bool()).unwrap_or(false);
    let removed_defaults: Vec<String> = array_of(payload, "removedDefaults")
        .iter()
        .map(default_message_key)
        .filter(|k| !k.is_empty())
        .collect();
    let edits = payload
        .get("defaultEdits")
        .filter(|x| x.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let builtin_items: &[Value] = builtin.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let plain: Vec<&Value> = builtin_items
        .iter()
        .filter(|c| c.is_object() && !truthy(field(c, "_bday")) && truthy(field(c, "text")))
        .collect();
    let default_set: Vec<String> = plain.iter().map(|c| default_message_key(c)).collect();
    let customs: Vec<Value> = msgs
        .iter()
        .filter(|m| {
            m.is_object()
                && m.get("origin").and_then(|x| x.as_str()) == Some("custom")
                && !default_set.contains(&default_message_key(m))
        })
        .cloned()
        .collect();
    let defaults: Vec<Value> = if cleared {
        Vec::new()
    } else {
        plain
            .iter()
            .filter(|c| !default_message_is_removed(c, &removed_defaults))
            .map(|c| {
                let mut m = c.as_object().cloned().unwrap_or_else(Map::new);
                if let Some(e) = default_message_edit(c, &edits).as_object() {
                    for (k, v) in e {
                        m.insert(k.clone(), v.clone());
                    }
                }
                m.insert("origin".to_string(), json!("default"));
                Value::Object(m)
            })
            .collect()
    };
    let feed_items: Vec<Value> = match p.message_cache.get("items") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|x| {
                json!({
                    "id": field(x, "id"),
                    "text": field(x, "text"),
                    "weight": or(field(x, "weight"), 1.0),
                    "source": if truthy(field(x, "source")) { field(x, "source").clone() } else { json!("feed") },
                    "nsfw": truthy(field(x, "nsfw")),
                })
            })
            .filter_map(|x| clean_feed_text(&x))
            .collect(),
        _ => Vec::new(),
    };
    let bdays: Vec<Value> = builtin_items
        .iter()
        .filter(|c| c.is_object() && truthy(field(c, "_bday")))
        .cloned()
        .collect();
    let mut out = customs;
    out.extend(defaults);
    out.extend(feed_items);
    out.extend(bdays);
    out
}

/// `eligibleCompliments` (`messages-core.js:66-111`): the pool for this instant, with
/// `%holiday%` resolved, `share` weights flattened into `weight`, and the holiday-day share
/// applied. `events` is the kiosk's calendar event list (the JS `EVENTS` global).
pub fn eligible_pool(
    comp: &[Value],
    builtin: &Value,
    events: &[Value],
    now_ms: f64,
    zone: &Zone,
) -> Vec<MessageItem> {
    let items: Vec<MessageItem> = comp.iter().map(MessageItem::from_value).collect();
    eligible_from(&[items.as_slice()], builtin, events, now_ms, zone)
}

/// [`eligible_pool`] over PRE-PARSED parts, in JS order (the rotation's time-filtered head, then
/// the cached time-independent tail — FX42-3): one eligibility implementation, so the cached tail
/// and a freshly assembled list cannot disagree.
pub fn eligible_from(
    parts: &[&[MessageItem]],
    builtin: &Value,
    events: &[Value],
    now_ms: f64,
    zone: &Zone,
) -> Vec<MessageItem> {
    let bucket = time_bucket(now_ms, zone);
    let md = month_day_code(now_ms, zone);
    let contexts = holiday_contexts_for_events(events, now_ms, zone);
    let holiday_name = holiday_display_name(&contexts);
    let mut out: Vec<MessageItem> = Vec::new();
    for c in parts.iter().flat_map(|p| p.iter()) {
        if !c.has_text {
            continue;
        }
        if let Some(when) = &c.when
            && !when.iter().any(|b| *b == bucket) {
                continue;
            }
        if let Some(date) = &c.date
            && *date != md {
                continue;
            }
        if !holiday_entry_matches(c, &contexts) {
            continue;
        }
        let mut text = c.text.clone();
        if text.contains("%holiday%") {
            if holiday_name.is_empty() {
                continue;
            }
            text = text.replace("%holiday%", &holiday_name);
        }
        out.push(MessageItem::eligible_message(c, text, or_one(c.weight)));
    }
    // Resolve `share` entries: weight them so each is ~share of the pool, softened by 1.55
    // because a dominant entry is usually the last-shown one (which the picker discounts).
    let fixed_sum: f64 = out
        .iter()
        .filter(|c| c.share.is_none())
        .fold(0.0, |s, c| s + c.weight);
    let fixed_sum = if fixed_sum == 0.0 { 1.0 } else { fixed_sum };
    for c in out.iter_mut().filter(|c| c.share.is_some()) {
        let f = 0.9f64.min(0.01f64.max(c.share.unwrap()));
        c.weight = 1.55 * f * fixed_sum / (1.0 - f);
    }
    for c in out.iter_mut() {
        c.share = None;
    }
    apply_holiday_message_share(&mut out);
    if out.is_empty() {
        for cv in builtin.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let c = MessageItem::from_value(cv);
            if c.has_text
                && c.when.is_none()
                && c.date.is_none()
                && !c.holiday
                && !to_string(field(cv, "text")).contains("%holiday%")
            {
                out.push(MessageItem::eligible_message(&c, to_string(field(cv, "text")), or_one(c.weight)));
            }
        }
    }
    out
}
