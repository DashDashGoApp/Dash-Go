//! F22j — the Settings page's DATA layer: the four `data-lazy` cards' reads and the exact write
//! routes, ported from 1.5.26's JS (tag v1.5.26, `app/ui/js/`).
//!
//! OT6/D52: `renderCtrlProfile`'s `GET /api/profile` and its `{profile,applyDefaults}` post are
//! GONE with the Performance-profile picker — the console has one tier, and no native code may ask
//! the server for a profile.
//!
//! Every path/body below is the one the frozen JS sends; a card that has never opened has no model
//! (`None`), which is what `control-lazy-loader.js` leaves behind.
use serde_json::{json, Value};

use super::auth::{AuthClient, AuthError};

/// `applyTiming` — `api("/api/lock/config","POST",{timeout})` (`control-location-lock.js:266`).
pub const LOCK_CONFIG_PATH: &str = "/api/lock/config";
/// `renderCtrlLocation` reads `CONFIG.lat/lon/locationName`; the editor's save is
/// `api("/api/location","POST",{lat,lon,city})` (`control-location-lock.js:158`).
pub const LOCATION_PATH: &str = "/api/location";
/// `api("/api/geocode?q="+encodeURIComponent(term))` (`control-location-lock.js:106`).
pub const GEOCODE_PATH: &str = "/api/geocode";
/// `api("/api/household/people","GET")` (`control-people.js:333`).
pub const PEOPLE_PATH: &str = "/api/household/people";
/// `peopleInboxPinMutate("/api/household/people/inbox-pin/set" | "/inbox-pin/remove")`
/// (`control-people.js:124,224`).
pub const PEOPLE_INBOX_SET: &str = "/api/household/people/inbox-pin/set";
pub const PEOPLE_INBOX_REMOVE: &str = "/api/household/people/inbox-pin/remove";
/// `peopleNotificationMutate` (`control-people.js:135`).
pub const PEOPLE_NOTIFICATIONS: &str = "/api/household/people/notifications";
/// The Lists / To Do card's reads (`control-todo.js`).
pub const TODO_STATUS: &str = "/api/todo/status";
pub const TODO_DOCK: &str = "/api/todo/dock";
/// `setTodoDashboardDockSlots` — `api("/api/todo/dock/slots","POST",{slots})` (`:279`).
pub const TODO_DOCK_SLOTS: &str = "/api/todo/dock/slots";
pub const TODO_SOURCE: &str = "/api/todo/source";
/// `api("/api/todo/lists","POST",{displayName:name})` (`:257`).
pub const TODO_LISTS: &str = "/api/todo/lists";
/// `todoMapSelect`'s `Save mapping` — `api("/api/todo/map","POST",body)` (`:317`).
pub const TODO_MAP: &str = "/api/todo/map";

/// `encodeURIComponent` — the unreserved set JS leaves alone plus its five extras
/// (`A-Za-z0-9-_.!~*'()`); everything else is UTF-8 percent-escaped.
pub fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')') {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One GET returning the raw document (the JS hands the parsed object straight to its renderer).
pub fn get(auth: &mut AuthClient, path: &str) -> Result<Value, AuthError> {
    auth.get_json_auth(path)
}

/// One POST with the exact body (`api(path,"POST",body)`, `control-api.js:56-67`).
pub fn post(auth: &mut AuthClient, path: &str, body: &Value) -> Result<Value, AuthError> {
    auth.post_json_auth(path, body)
}

/// `applyTiming`: `{timeout:opt.value}` (`control-location-lock.js:266`).
pub fn lock_timeout(auth: &mut AuthClient, value: &str) -> Result<Value, AuthError> {
    post(auth, LOCK_CONFIG_PATH, &json!({ "timeout": value }))
}

/// `api("/api/geocode?q="+encodeURIComponent(term))` (`control-location-lock.js:106`).
pub fn geocode(auth: &mut AuthClient, term: &str) -> Result<Value, AuthError> {
    get(auth, &format!("{GEOCODE_PATH}?q={}", encode_component(term)))
}

/// `api("/api/location","POST",{lat:m.lat,lon:m.lon,city:m.city})` (`:158`).
pub fn set_location(auth: &mut AuthClient, lat: f64, lon: f64, city: &str) -> Result<Value, AuthError> {
    post(auth, LOCATION_PATH, &json!({ "lat": lat, "lon": lon, "city": city }))
}

/// `peopleControlMutate(body)` — `POST /api/household/people` with the op object (`control-people.js:47`).
pub fn people_op(auth: &mut AuthClient, body: &Value) -> Result<Value, AuthError> {
    post(auth, PEOPLE_PATH, body)
}

/// `peopleInboxPinMutate` (`:66`).
pub fn people_inbox_pin(auth: &mut AuthClient, set: bool, person_id: &str, pin: Option<&str>) -> Result<Value, AuthError> {
    let mut body = json!({ "personId": person_id });
    if let Some(p) = pin {
        body["pin"] = json!(p);
    }
    post(auth, if set { PEOPLE_INBOX_SET } else { PEOPLE_INBOX_REMOVE }, &body)
}

/// `peopleNotificationMutate` — all three flags, coerced with `!!` (`control-people.js:135-140`).
pub fn people_notifications(auth: &mut AuthClient, person_id: &str, urgent: bool, messages: bool, previews: bool) -> Result<Value, AuthError> {
    post(auth, PEOPLE_NOTIFICATIONS, &json!({
        "personId": person_id,
        "urgentHousehold": urgent,
        "privateMessages": messages,
        "privatePreviews": previews,
    }))
}

/// `todoDashboardDockSlots` (`control-todo.js:21-26`): both slots default ON, and an all-false
/// object falls back to both on (a dock with no slot selected would never appear).
pub fn dock_slots(d: &Value) -> (bool, bool) {
    let raw = d.get("dashboardDockSlots");
    let on = |k: &str| raw.and_then(|r| r.get(k)).and_then(Value::as_bool).unwrap_or(true);
    let (t, g) = (on("todo"), on("grocery"));
    if !t && !g {
        (true, true)
    } else {
        (t, g)
    }
}

/// `todoDashboardDockSlotLabel` (`:27`): the slot names the messages use.
pub fn slots_named(t: bool, g: bool) -> String {
    match (t, g) {
        (true, true) => "To Do and Grocery".into(),
        (true, false) => "To Do".into(),
        (false, true) => "Grocery".into(),
        _ => String::new(),
    }
}

/// The last-visible-slot refusal (`control-todo.js:166-169`).
pub const SLOT_REFUSAL: &str = "Choose at least one list for the Bottom Lists dock.";

/// `setTodoDashboardDockVisible` — `{enabled:!!enabled}` (`control-todo.js:268`).
pub fn todo_dock(auth: &mut AuthClient, enabled: bool) -> Result<Value, AuthError> {
    post(auth, TODO_DOCK, &json!({ "enabled": enabled }))
}

/// `setTodoDashboardDockSlots` — `{slots}` (`:279`).
pub fn todo_dock_slots(auth: &mut AuthClient, slots: &Value) -> Result<Value, AuthError> {
    post(auth, TODO_DOCK_SLOTS, &json!({ "slots": slots }))
}

/// `api("/api/todo/source","POST",{syncMode:"local"|"microsoft"})` (`:179,184`).
pub fn todo_source(auth: &mut AuthClient, mode: &str) -> Result<Value, AuthError> {
    post(auth, TODO_SOURCE, &json!({ "syncMode": mode }))
}

/// `api("/api/todo/lists","POST",{displayName:name})` (`:257`).
pub fn todo_create_list(auth: &mut AuthClient, name: &str) -> Result<Value, AuthError> {
    post(auth, TODO_LISTS, &json!({ "displayName": name }))
}

/// `todoMapSelect`'s save — `body[slot]=sel.value` (`:315-317`).
pub fn todo_map(auth: &mut AuthClient, slot: &str, list: &str) -> Result<Value, AuthError> {
    let mut body = serde_json::Map::new();
    body.insert(slot.to_string(), json!(list));
    post(auth, TODO_MAP, &Value::Object(body))
}

/// `Number(x).toFixed(n)` — JS rounds half away from zero on the decimal string, so `0.5` at 4 dp
/// is `0.5000` and `-0.25` is `-0.2500`.
pub fn to_fixed(v: f64, n: usize) -> String {
    format!("{v:.n$}")
}

/// `lat.toFixed(4)+", "+lon.toFixed(4)` (`control-location-lock.js:19`), with the JS guard:
/// a non-finite pair paints `Coordinates unavailable`.
pub fn coords(v: &Value) -> String {
    let lat = v.get("lat").and_then(|x| x.as_f64());
    let lon = v.get("lon").and_then(|x| x.as_f64());
    match (lat, lon) {
        (Some(a), Some(b)) => format!("{}, {}", to_fixed(a, 4), to_fixed(b, 4)),
        _ => "Coordinates unavailable".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_component_matches_js() {
        assert_eq!(encode_component("Sample Town"), "Sample%20Town");
        assert_eq!(encode_component("a-b_c.d!e~f*g'h(i)"), "a-b_c.d!e~f*g'h(i)");
        assert_eq!(encode_component("Zürich"), "Z%C3%BCrich");
    }

    #[test]
    fn coords_pads_to_four_dp() {
        assert_eq!(coords(&json!({"lat":0.5,"lon":0.5})), "0.5000, 0.5000");
        assert_eq!(coords(&json!({})), "Coordinates unavailable");
    }
}
