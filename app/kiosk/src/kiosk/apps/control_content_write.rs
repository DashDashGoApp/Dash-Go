//! F22i — the Messages page's WRITES: one function per 1.5.26 write path, each sending the JS's
//! exact JSON body (key order included, as `JSON.stringify` keeps the literal's insertion order)
//! through `AuthClient::post_raw_auth` (the console's `X-Dashboard-Token`).
//!
//! Quoted per route in `control_content.rs`'s module doc; the bodies are copied from
//! `control-content-osk.js`, `control-message-schedules.js` and `control-special-feeds.js`.
use serde_json::{json, Value};

use crate::data::auth::AuthError;
use crate::kiosk::apps::control::{Act, Control};

use super::control_content::{norm_text, ContentState};
use super::control_content_form::Form;

/// What a write did: the console action plus the `ctrlMsg` line.
pub struct Done {
    pub act: Act,
    pub msg: String,
}

impl Done {
    pub(super) fn rebuild() -> Done {
        Done { act: Act::Rebuild, msg: String::new() }
    }
    pub(super) fn say(m: String) -> Done {
        Done { act: Act::Rebuild, msg: m }
    }
}

/// One JSON object with the keys in the order given (the JS literal's own order).
/// The one implementation lives in `data::json_body`, next to the client that sends these bodies.
pub(super) use crate::data::json_body::obj;

/// `find` one row by id inside a payload (`{items:[…]}`, `{messages:[…]}` or a bare list).
pub(super) fn find(v: &Option<Value>, id: Option<i64>) -> Value {
    let Some(id) = id else { return Value::Null };
    let Some(v) = v else { return Value::Null };
    for key in ["items", "messages"] {
        if let Some(a) = v.get(key).and_then(Value::as_array)
            && let Some(r) = a.iter().find(|r| r.get("id").and_then(Value::as_i64) == Some(id)) {
                return r.clone();
            }
    }
    if let Some(a) = v.as_array()
        && let Some(r) = a.iter().find(|r| r.get("id").and_then(Value::as_i64) == Some(id)) {
            return r.clone();
        }
    Value::Null
}

pub(super) fn delete(c: &mut Control, st: &mut ContentState, sec: usize, path: &str, id: i64, msg: &str) -> Done {
    let raw = obj(&[("id", json!(id))]);
    post_msg(c, st, sec, path, &raw, msg)
}

pub(super) fn post_msg(c: &mut Control, st: &mut ContentState, sec: usize, path: &str, raw: &str, msg: &str) -> Done {
    match st.post_raw(c, path, raw) {
        Ok(_) => Done::say(st.after(c, sec, msg)),
        Err(AuthError::Locked) => {
            c.relock();
            Done::rebuild()
        }
        Err(e) => Done::say(e.message()),
    }
}

/// `MM-DD`.
fn mmdd(s: &str) -> bool {
    s.len() == 5 && s.as_bytes()[2] == b'-' && s.chars().filter(|c| c.is_ascii_digit()).count() == 4
}

/// `YYYY-MM-DD`.
fn ymd(s: &str) -> bool {
    s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' && s.chars().filter(|c| c.is_ascii_digit()).count() == 8
}

/// The personal-message editor's save (`control-content-osk.js:162-173`).
pub(super) fn save(c: &mut Control, st: &mut ContentState, _now: i64) -> Done {
    let Some(form) = st.form.clone() else { return Done::rebuild() };
    let text = form.trimmed(0);
    let date = form.trimmed(1);
    if text.is_empty() {
        return Done::say("Message text can't be empty.".into());
    }
    if !date.is_empty() && !mmdd(&date) {
        return Done::say("Date must be MM-DD, e.g. 10-04.".into());
    }
    let mut pairs: Vec<(&str, Value)> = vec![("text", json!(text))];
    if !date.is_empty() {
        pairs.push(("date", json!(date)));
    }
    pairs.push(("weight", json!(form.weight)));
    pairs.push(("origin", json!("custom")));
    if let Some(id) = form.id {
        pairs.push(("id", json!(id)));
    }
    let (path, msg) = if form.id.is_some() { ("/api/compliments/update", "Message updated.") } else { ("/api/compliments/add", "Message added.") };
    let d = post_msg(c, st, 0, path, &obj(&pairs), msg);
    if d.msg == msg {
        st.form = None;
    }
    d
}

/// `control-message-schedules.js:19-24`.
pub(super) fn temp_add(c: &mut Control, st: &mut ContentState) -> Done {
    let Some(form) = st.form.clone().filter(|f| f.sec == 1) else { return Done::rebuild() };
    let raw = obj(&[("text", json!(form.value(0))), ("expires", json!(format!("{}m", form.dur))), ("weight", json!(form.weight))]);
    let d = post_msg(c, st, 1, "/api/temporary-messages/add", &raw, "Temporary message added.");
    if d.msg == "Temporary message added." {
        st.form = None;
    }
    d
}

/// `control-message-schedules.js:131-137`.
pub(super) fn sched_save(c: &mut Control, st: &mut ContentState) -> Done {
    let Some(form) = st.form.clone() else { return Done::rebuild() };
    let days: Vec<usize> = (0..7).filter(|i| form.days[*i]).collect();
    let mut pairs: Vec<(&str, Value)> = vec![
        ("text", json!(form.value(0))),
        ("startDate", json!(form.value(1))),
        ("startTime", json!(form.value(2))),
        ("endTime", json!(form.value(3))),
        ("endDate", json!(form.value(4))),
        ("recurrence", json!(form.rec)),
        ("weight", json!(form.weight)),
        ("days", json!(days)),
        ("intervalMonths", json!(form.im)),
        ("intervalWeeks", json!(form.iw)),
    ];
    if let Some(id) = form.id {
        pairs.push(("id", json!(id)));
    }
    let (path, msg) = if form.id.is_some() {
        ("/api/scheduled-messages/update", "Scheduled message updated.")
    } else {
        ("/api/scheduled-messages/add", "Scheduled message added.")
    };
    let mut d = post_msg(c, st, 2, path, &obj(&pairs), msg);
    if d.msg != msg {
        d.msg = format!("Could not save scheduled message: {}", d.msg);
    } else {
        st.form = None;
    }
    d
}

/// `control-special-feeds.js:237-239`.
pub(super) fn feed_save(c: &mut Control, st: &mut ContentState) -> Done {
    let Some(form) = st.form.clone() else { return Done::rebuild() };
    let Some(id) = form.id else { return Done::rebuild() };
    let raw = obj(&[("id", json!(id)), ("text", json!(form.value(0))), ("weight", json!(form.weight))]);
    let d = post_msg(c, st, 6, "/api/message-sources/item/update", &raw, "Pulled item updated.");
    if d.msg == "Pulled item updated." {
        st.form = None;
    }
    d
}

/// `control-special-feeds.js:184-196`: `{enabled, refresh, manual}`.
pub(super) fn save_sources(c: &mut Control, st: &mut ContentState) -> Done {
    let Some(v) = st.cards[7].data.clone() else { return Done::rebuild() };
    let enabled = enabled_list(&v);
    let raw = obj(&[("enabled", json!(enabled)), ("refresh", json!(false)), ("manual", json!(false))]);
    post_msg(c, st, 7, "/api/message-sources", &raw, "Feed providers saved.")
}

/// The `prefs.enabled` list a sources payload carries.
fn enabled_list(v: &Value) -> Vec<String> {
    v.get("prefs")
        .and_then(|p| p.get("enabled"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// One `caction` press in the source grid (`:177`): add/remove the id in the local enabled set.
pub(super) fn toggle_source(st: &mut ContentState, id: &str) {
    let Some(card) = st.cards[7].data.as_mut() else { return };
    let mut list = enabled_list(card);
    if let Some(i) = list.iter().position(|e| e == id) {
        list.remove(i);
    } else {
        list.push(id.to_string());
    }
    if let Some(prefs) = card.get_mut("prefs").and_then(Value::as_object_mut) {
        prefs.insert("enabled".into(), json!(list));
    }
}

/// `control-special-feeds.js:49-58` — `{name, date[, id]}`.
pub(super) fn bday_save(c: &mut Control, st: &mut ContentState) -> Done {
    let Some(form) = st.form.clone() else { return Done::rebuild() };
    let name = form.trimmed(0);
    let date = form.trimmed(1);
    if name.is_empty() || !mmdd(&date) {
        return Done::say("Use a name and MM-DD date.".into());
    }
    let mut pairs: Vec<(&str, Value)> = vec![("name", json!(name)), ("date", json!(date))];
    if let Some(id) = form.id {
        pairs.push(("id", json!(id)));
    }
    let (path, msg) = if form.id.is_some() { ("/api/birthdays/update", "Birthday updated.") } else { ("/api/birthdays/add", "Birthday added.") };
    let d = post_msg(c, st, 3, path, &obj(&pairs), msg);
    if d.msg == msg {
        st.form = None;
    }
    d
}

/// `control-special-feeds.js:93-101` — `{label, date[, id]}`, `MM-DD` or `YYYY-MM-DD`.
pub(super) fn celeb_save(c: &mut Control, st: &mut ContentState) -> Done {
    let Some(form) = st.form.clone() else { return Done::rebuild() };
    let label = form.trimmed(0);
    let date = form.trimmed(1);
    if label.is_empty() || !(mmdd(&date) || ymd(&date)) {
        return Done::say("Use a label and MM-DD or YYYY-MM-DD date.".into());
    }
    let mut pairs: Vec<(&str, Value)> = vec![("label", json!(label)), ("date", json!(date))];
    if let Some(id) = form.id {
        pairs.push(("id", json!(id)));
    }
    let (path, msg) = if form.id.is_some() {
        ("/api/celebrations/update", "Celebration updated.")
    } else {
        ("/api/celebrations/add", "Celebration added.")
    };
    let d = post_msg(c, st, 4, path, &obj(&pairs), msg);
    if d.msg == msg {
        st.form = None;
    }
    d
}

/// The feeds (6) / sources (7) card's presses (`control-special-feeds.js:200-246,111-198`).
pub(super) fn feeds_act(c: &mut Control, st: &mut ContentState, kind: &str, rest: &str, _tag: &str, now_ms: i64) -> Option<Done> {
    let num = |s: &str| s.parse::<i64>().ok();
    match kind {
        "refresh" => {
            let raw = obj(&[("manual", json!(true))]);
            let mut d = post_msg(c, st, 6, "/api/message-sources/refresh", &raw, "");
            // The switches' own status comes from the same read; unsaved choices stay as they are.
            let prefs = st.cards[7].data.as_ref().and_then(|v| v.get("prefs").cloned());
            st.cards[7].data = None;
            st.load(c, 7);
            if let (Some(p), Some(card)) = (prefs, st.cards[7].data.as_mut().and_then(Value::as_object_mut)) {
                card.insert("prefs".into(), p);
            }
            d.msg = if d.msg.is_empty() { "Message feeds refreshed.".into() } else { format!("Feed refresh failed: {}", d.msg) };
            Some(d)
        }
        "feed-edit" => {
            let cache = st.cards[6].data.as_ref().and_then(|v| v.get("cache").cloned());
            let row = find(&cache, num(rest));
            st.form = Some(Form::build(6, &row, now_ms));
            Some(Done::rebuild())
        }
        "feed-save" => Some(feed_save(c, st)),
        "feed-del" => {
            let id = num(rest)?;
            let raw = obj(&[("id", json!(id))]);
            Some(post_msg(c, st, 6, "/api/message-sources/item/delete", &raw, "Pulled item deleted. It will stay removed after refresh."))
        }
        "src" => {
            toggle_source(st, rest);
            Some(Done::rebuild())
        }
        "save-sel" => Some(save_sources(c, st)),
        "providers" => {
            st.providers_open = !st.providers_open;
            Some(Done::rebuild())
        }
        _ => None,
    }
}

/// The Default-messages card's presses (`control-content-osk.js:202-260`).
pub(super) fn defaults_act(c: &mut Control, st: &mut ContentState, kind: &str, rest: &str, _tag: &str, _now_ms: i64) -> Option<Done> {
    match kind {
        "drawer" => {
            st.drawer = !st.drawer;
            Some(Done::rebuild())
        }
        "restore-all" => Some(post_msg(c, st, 5, "/api/compliments/defaults/add-all", "{}", "All default messages restored.")),
        "hide-all" => {
            let keys: Vec<String> = st.builtins.iter().map(|b| norm_text(b.get("text").and_then(Value::as_str).unwrap_or(""))).filter(|k| !k.is_empty()).collect();
            let raw = obj(&[("keys", json!(keys))]);
            Some(post_msg(c, st, 5, "/api/compliments/defaults/remove-all", &raw, "All default messages hidden."))
        }
        "toggle" => {
            let i = rest.parse::<usize>().ok()?;
            let b = st.builtins.get(i).cloned()?;
            let key = norm_text(b.get("text").and_then(Value::as_str).unwrap_or(""));
            let mut legacy: Vec<String> = b.get("legacyKeys").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(norm_text)).collect()).unwrap_or_default();
            legacy.retain(|k| !k.is_empty());
            let is_removed = st.cleared || st.removed.contains(&key);
            let all: Vec<String> = st.builtins.iter().map(|d| norm_text(d.get("text").and_then(Value::as_str).unwrap_or(""))).filter(|k| !k.is_empty()).collect();
            let raw = obj(&[
                ("key", json!(key)),
                ("legacyKeys", json!(legacy)),
                ("removed", json!(!is_removed)),
                ("allKeys", json!(all)),
            ]);
            let m = post_msg(c, st, 5, "/api/compliments/defaults/toggle", &raw, "");
            Some(Done::say(m.msg))
        }
        _ => None,
    }
}
