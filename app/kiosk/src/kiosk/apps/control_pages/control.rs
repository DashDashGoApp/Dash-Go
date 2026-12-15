//! F22j — Control page: SETTINGS (`#ctrlpage-control`, slug `control`). The five `data-lazy` cards'
//! first-open reads, their press router and the exact writes; the paint half lives in
//! `scene_build/control_set*.rs`. `apps/control.rs` and `scene_build/control.rs` are untouched: this
//! module is the page's only registry entry (`apps/control_pages/mod.rs::PAGES`).
//!
//! 1.5.26 anchors, quoted:
//! * the page is `data-accordion` and every card is `data-lazy` (`app/index.html:120-131`): a body is
//!   built on its FIRST `toggle` and `control-lazy-loader.js` never evicts it.
//! OT6/D52: the Performance-profile card ("profile", `api("/api/profile")`,
//! `{profile,applyDefaults}`) is GONE — the native console has one tier, and the six settings that
//! card could set all keep their own Control editors. No `/api/profile` caller remains here.
//! * security — `renderCtrlSecurity` re-reads `GET /api/lock/status` on every render
//!   (`control-location-lock.js:249`); a timing choice posts `{timeout:opt.value}` to
//!   `/api/lock/config` (`:266`).
//! * location — the card paints `CONFIG.lat/lon/locationName`; the editor searches
//!   `GET /api/geocode?q=…` (`:106`) and saves `POST /api/location {lat,lon,city}` (`:158`).
//! * people — `GET /api/household/people` (`control-people.js:333`) with
//!   `POST /api/household/people {op}` (`:47`), `/notifications` (`:135`) and
//!   `/inbox-pin/{set,remove}` (`:66`).
//!
//! What is NOT wired yet is listed in the chunk doc (F22j): the people add/rename text fields and the
//! location search term need the kiosk OSK, and this page owns no OSK field seam yet.
use serde_json::{json, Value};

use crate::data::settings_page as api;
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::Rect;

use super::super::control::{Act, Control};
use super::ctl_lane::{self, Site};

/// The four cards' lazy models plus this page's own transient state.
#[derive(Default)]
pub struct SettingsState {
    pub open: Option<usize>,
    pub security: Option<Value>,
    pub location: Option<Value>,
    pub geo: Option<Value>,
    pub people: Option<Value>,
    pub todo: Option<Value>,
    /// The location editor's search term (`oskInput`'s field value).
    pub search: String,
    /// `locEditor(row)` replaced the saved-location card.
    pub loc_editing: bool,
    /// The armed confirm: `(tag, deadline_ms)`.
    pub armed: Option<(String, i64)>,
    /// `CTRL_PEOPLE_STATE.confirm` — `(kind, person id)` for the row's confirm card.
    pub confirm: Option<(String, String)>,
    /// FX66-1: `CTRL_PEOPLE_STATE.editing` — the row showing `peopleRenameForm`.
    pub rename: Option<super::control_people_acts::RenameForm>,
    /// FX66-2: `CTRL_PEOPLE_STATE.pinEditing` — the row showing `peopleInboxPINForm`, plus the
    /// numeric keypad's own working state while it is open.
    pub pin_form: Option<super::control_people_acts::PinForm>,
    /// F22j-b: the live OSK seam for this page's three text fields (`control_osk`).
    pub osk: super::control_osk::Seam,
    /// F27: `renderPinForm`'s live form while the Security card shows one (`control_sec_acts`).
    pub pin: Option<super::control_sec_acts::PinForm>,
    /// FX57: the lines owed to requests still out, keyed by the site they were submitted on.
    pub pending: Vec<(Site, After)>,
    /// FX59: card `i`'s first read is still OUT (`1 << i`). 1.5.26 paints a body in that window —
    /// `ctrlSetLoading` (`control-ui.js:102`), `ctrlStateCard("loading", …)` or, for Location, the
    /// card itself (`renderCtrlLocation` never awaits) — so the opening frame is not empty.
    pub owed: u8,
}

/// FX63-0: `After` and the `SettingsState` masks (`owed`/`park`/`is_armed`) live in `ctl_owed.rs`
/// — a pure move that keeps this file inside the 400-line guard.
#[path = "ctl_owed.rs"]
mod owed;
pub use owed::After;

/// One press on the Settings page. `None` = not this page's tag.
pub(crate) fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Act> {
    // The `sec:<n>` tags are shared by EVERY page's cards, so a page must claim them only while its
    // own tab is showing (`PAGES::tap` walks the pages in tab order and the Settings page precedes
    // System).
    if c.tab != super::super::control::Tab::Settings {
        return None;
    }
    if let Some(rest) = tag.strip_prefix("sec:") {
        let idx: usize = rest.parse().ok()?;
        let open = c.settingspage.as_ref().and_then(|s| s.open) != Some(idx);
        let mut st = c.settingspage.take().unwrap_or_default();
        st.open = if open { Some(idx) } else { None };
        c.settingspage = Some(st);
        if open && !loaded(c, idx) {
            load(c, idx);
        }
        return Some(Act::Rebuild);
    }
    // F22j-b: the OSK text seam (its own module keeps this page inside the size guard).
    if tag.starts_with("osk:") {
        return super::control_osk::on_tap(c, tag, now_ms);
    }
    // F22m: the Lists card's local writes (`control-todo.js`), in their own module.
    if let Some(rest) = tag.strip_prefix("set:todo:") {
        let rest = rest.to_string();
        return super::control_todo_acts::tap(c, &rest, now_ms);
    }
    // FX66-1/FX66-2: the People forms' buttons and the inbox-PIN keypad's caps (`peopleRenameForm`,
    // `peopleInboxPINForm`, `peopleOpenInboxPINKeypad`).
    if tag.starts_with("pp:") {
        return super::control_people_acts::press(c, tag);
    }
    if !tag.starts_with("set:") {
        return None;
    }
    if let Some(value) = tag.strip_prefix("set:sec:timing:") {
        let value = value.to_string();
        submit(c, ctl_lane::SET_LOCKCFG, api::LOCK_CONFIG_PATH, json!({ "timeout": value }), Some(After::Timing));
        return Some(Act::Rebuild);
    }
    // F27: the Security card's PIN form and `Lock now` (`renderPinForm` / `submitPinForm`, `:112-183`
    // and `:224-230`). The form's own pad is `set:sec:pin:<key>`; its state is `SettingsState::pin`.
    if let Some(rest) = tag.strip_prefix("set:sec:")
        && let Some(a) = super::control_sec_acts::tap(c, rest, now_ms) {
            return Some(a);
        }
    if tag == "set:loc:edit" || tag == "set:loc:cancel" {
        let edit = tag == "set:loc:edit";
        put(c, |s| s.loc_editing = edit);
        return Some(Act::Rebuild);
    }
    if tag == "set:loc:search" {
        let term = c.settingspage.as_ref().map(|s| s.search.clone()).unwrap_or_default();
        if term.trim().is_empty() {
            c.msg = "Type a city name first.".into();
            return Some(Act::Rebuild);
        }
        let (port, token) = (c.port(), c.token().unwrap_or_default());
        let path = format!("{}?q={}", api::GEOCODE_PATH, api::encode_component(term.trim()));
        ctl_lane::get_auth(port, &token, ctl_lane::SET_GEO, &path);
        return Some(Act::Rebuild);
    }
    if let Some(i) = tag.strip_prefix("set:loc:use:") {
        let i: usize = i.parse().ok()?;
        let m = c.settingspage.as_ref().and_then(|s| s.geo.as_ref()).and_then(|g| g.get("results")).and_then(|r| r.as_array()).and_then(|a| a.get(i)).cloned();
        let Some(m) = m else { return Some(Act::None) };
        let lat = m.get("lat").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let lon = m.get("lon").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let city = m.get("city").or_else(|| m.get("label")).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let label = m.get("label").or_else(|| m.get("city")).and_then(|x| x.as_str()).unwrap_or("this location").to_string();
        let city2 = city.clone();
        submit(c, ctl_lane::SET_LOC_W, api::LOCATION_PATH, json!({ "lat": lat, "lon": lon, "city": city }), Some(After::Loc { lat, lon, city: city2, label }));
        return Some(Act::Rebuild);
    }
    if let Some(rest) = tag.strip_prefix("set:people:") {
        // FX66-1/FX66-2: the two forms' own openers (`rename` / `pin`) live with their state.
        if let Some(a) = super::control_people_acts::tap(c, tag) {
            return Some(a);
        }
        let (op, id) = rest.split_once(':').unwrap_or((rest, ""));
        match op {
            "archive" | "remove" => {
                put(c, |s| s.confirm = Some((op.to_string(), id.to_string())));
                return Some(Act::Rebuild);
            }
            "cancel" => {
                put(c, |s| s.confirm = None);
                return Some(Act::Rebuild);
            }
            "confirm-archive" => return Some(people_op(c, json!({ "op": "archive", "id": id }))),
            "restore" => return Some(people_op(c, json!({ "op": "restore", "id": id }))),
            "confirm-remove" => return Some(people_op(c, json!({ "op": "delete", "id": id, "resolution": "unassign", "reassignTo": "" }))),
            "pin-remove" => {
                put(c, |s| s.confirm = Some(("remove-pin".into(), id.into())));
                return Some(Act::Rebuild);
            }
            "confirm-pin-remove" => {
                submit(c, ctl_lane::SET_PEOPLE_W, api::PEOPLE_INBOX_REMOVE, json!({ "personId": id }), Some(After::People { msg: "Personal inbox PIN removed.".into(), fail: "Personal inbox PIN could not be updated" }));
                return Some(Act::Rebuild);
            }
            "notif" => {
                let (pid, flag) = id.split_once(':').unwrap_or((id, "urgentHousehold"));
                let (u, m, p) = notif_flags(&people_person(c, pid));
                let (nu, nm, np) = match flag {
                    "urgentHousehold" => (!u, m, p),
                    "privateMessages" => (u, !m, if m { p } else { false }),
                    _ => (u, m, !p),
                };
                submit(c, ctl_lane::SET_PEOPLE_W, api::PEOPLE_NOTIFICATIONS, json!({ "personId": pid, "urgentHousehold": nu, "privateMessages": nm, "privatePreviews": np }), Some(After::People { msg: "External notification preferences updated.".into(), fail: "External notification preferences could not be updated" }));
                return Some(Act::Rebuild);
            }
            _ => return Some(Act::None),
        }
    }
    Some(Act::None)
}

pub(crate) fn people_person(c: &Control, id: &str) -> Value {
    c.settingspage
        .as_ref()
        .and_then(|s| s.people.as_ref())
        .and_then(|p| p.get("people"))
        .and_then(|p| p.as_array())
        .and_then(|a| a.iter().find(|p| p.get("id").and_then(|i| i.as_str()) == Some(id)))
        .cloned()
        .unwrap_or(Value::Null)
}

fn notif_flags(person: &Value) -> (bool, bool, bool) {
    let n = person.get("notifications");
    let f = |k: &str| n.and_then(|n| n.get(k)).and_then(|b| b.as_bool()).unwrap_or(false);
    (f("urgentHousehold"), f("privateMessages"), f("privatePreviews"))
}

pub(crate) fn people_op(c: &mut Control, body: Value) -> Act {
    submit(c, ctl_lane::SET_PEOPLE_W, api::PEOPLE_PATH, body, Some(After::People { msg: "People updated.".into(), fail: "People could not be updated." }));
    Act::Rebuild
}

/// Hand one Settings write to the lane, parking the line its answer owes.
pub(crate) fn submit(c: &mut Control, site: Site, path: &str, body: Value, after: Option<After>) {
    let (port, token) = (c.port(), c.token().unwrap_or_default());
    if ctl_lane::post_auth_once(port, &token, site, path, &body)
        && let Some(a) = after {
            let mut st = c.settingspage.take().unwrap_or_default();
            st.park(site, a);
            c.settingspage = Some(st);
        }
}

/// True when card `idx` already has its model (`data-lazy` bodies are built ONCE).
fn loaded(c: &Control, idx: usize) -> bool {
    let Some(st) = c.settingspage.as_ref() else { return false };
    match idx {
        0 => st.security.is_some(),
        1 => st.location.is_some(),
        2 => st.people.is_some(),
        _ => st.todo.is_some(),
    }
}

/// A card's first-open read (`data-lazy`) — on the console's request lane (FX57).
pub(crate) fn load(c: &mut Control, idx: usize) {
    let (port, token) = (c.port(), c.token().unwrap_or_default());
    let (site, path) = match idx {
        // `renderCtrlSecurity` re-reads the lock status, which also keeps the pad's state fresh.
        0 => (ctl_lane::SET_SECURITY, crate::data::control_api::LOCK_STATUS_PATH),
        1 => (ctl_lane::SET_LOCATION, api::LOCATION_PATH),
        2 => (ctl_lane::SET_PEOPLE, api::PEOPLE_PATH),
        _ => (ctl_lane::SET_TODO, api::TODO_STATUS),
    };
    // FX59: the card's body is owed from here until its own answer adopts (`settings_adopt`), which
    // is the window 1.5.26 paints the pre-answer body in.
    put(c, |s| s.owe(idx, true));
    ctl_lane::get_auth(port, &token, site, path);
}

/// FX57: the answer half (`settings_adopt.rs`), split out for the 400-line guard.
#[path = "settings_adopt.rs"]
pub(crate) mod adopt;

/// Submit the card's own lock re-read (`renderCtrlSecurity` after a write) on [`ctl_lane::SET_REREAD`].
pub(crate) fn reread_lock(c: &mut Control) {
    let (port, token) = (c.port(), c.token().unwrap_or_default());
    ctl_lane::get_auth(port, &token, ctl_lane::SET_REREAD, crate::data::control_api::LOCK_STATUS_PATH);
}

pub(crate) fn put(c: &mut Control, f: impl FnOnce(&mut SettingsState)) {
    let mut st = c.settingspage.take().unwrap_or_default();
    f(&mut st);
    c.settingspage = Some(st);
}

impl Control {
    /// Test seam: seed the in-memory session token (`CTRL_TOKEN`) without a PIN round trip.
    #[doc(hidden)]
    pub fn set_token_for_test(&mut self, t: &str) {
        self.auth.set_token_for_test(t);
    }

    /// Test seam: press a Settings-page tag directly (the live OSK seam's tags, e.g. a rename
    /// field's, are painted only when that form is open; a device reaches them through the same
    /// router — `apps/control.rs`'s tap).
    #[doc(hidden)]
    pub fn tap_tag_for_test(&mut self, tag: &str, now_ms: i64) -> bool {
        tap(self, tag, now_ms).is_some()
    }

    /// Test seam: hand the live keyboard one cap token (`osk_live`'s grammar).
    #[doc(hidden)]
    pub fn osk_key_for_test(&mut self, token: &str) {
        self.tap_tag_for_test(&format!("osk:key:{token}"), 1_797_000_000_000);
    }

    /// Test seam: type into the Location editor's search field (the kiosk OSK's job on a device).
    #[doc(hidden)]
    pub fn set_search_for_test(&mut self, term: &str) {
        let mut st = self.settingspage.take().unwrap_or_default();
        st.search = term.to_string();
        self.settingspage = Some(st);
    }
}

/// The page painter (`scene_build/control_set.rs`).
pub(crate) fn paint(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    crate::scene_build::control_set::control_page(p, spec, page, cursor, root)
}
