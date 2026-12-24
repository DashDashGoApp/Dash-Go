//! F22e — the Display cards' WRITES, kept out of `apps/control.rs` for the 400-line guard.
//!
//! Every press on Weather & alerts, Event maps & cache and Screen controls lands here through
//! `Control::tap`'s `wx:`/`map:`/`scr:` prefix branch. The JS each tag mirrors:
//! * `wx:refresh` — `loadWeather()` then re-render (`control-display-weather.js:52`): a READ, no POST;
//! * `wx:monitor` / `wx:private` / `wx:standard` / `wx:expanded` / `scr:night` / `scr:sched` /
//!   `wx:mute` — one `postSettings()` patch (the shared full-body POST, `data::settings_post`);
//! * `wx:preview` — `previewAlertBanner()` (`settings-alerts.js:130-140`): the state machine hands the
//!   caller the alert to raise and CLOSES the console;
//! * `map:prewarm` / `map:cleanup` / `map:clear-*` — the maps POSTs (`control-cache.js:74-82`) with the
//!   exact bodies the JS builds;
//! * `scr:off` / `scr:on` — `requestDisplaySleep()` / `requestDisplayWake({override:true})`
//!   (`:53,73`), whose bodies are the empty object;
//! * `scr:off-time` / `scr:on-time` / `scr:save` / `scr:cancel` — the inline time editor
//!   (`control-navigation.js:64-76`), including its `HH:MM` test and its `Use HH:MM, e.g. 22:30`
//!   message.
use serde_json::{json, Value};

use crate::data::display_api;

use super::{Act, Control};
use crate::kiosk::apps::control::Tab;
use crate::kiosk::apps::control_display::After;
use crate::kiosk::apps::control_pages::ctl_lane;

impl Control {
    /// `showPinLock`'s two pre-loaded states: an unusable configuration, or a lockout still running
    /// (`control-location-lock.js:334-341`).
    pub(super) fn open_notice(&mut self) -> String {
        if !self.lock.available {
            let e = if self.lock.error.is_empty() {
                "PIN protection configuration is unavailable. Use local recovery.".to_string()
            } else {
                self.lock.error.clone()
            };
            return e;
        }
        if self.lock.lockout_remaining > 0 {
            self.pad.set_lockout(self.lock.lockout_remaining);
            return self.pad.notice().to_string();
        }
        String::new()
    }

    /// The `data-lazy` card's own read, on its first open (`control-display-weather.js:41`,
    /// `control-cache.js:85`).
    pub(crate) fn load_display_card(&mut self, idx: usize) {
        let (port, token) = (self.port(), self.auth.token().to_string());
        match idx {
            3 if self.weather.is_none() => {
                // FX63-1: the card owes its body until this answer paints it (a re-open of a
                // loaded card dials nothing — `data-loaded` — so it owes nothing either).
                if let Some(st) = self.display.as_mut() {
                    st.owe(3, true);
                }
                ctl_lane::get_auth(port, &token, ctl_lane::DISP_WEATHER, display_api::WEATHER_PATH);
            }
            4 if self.maps.is_none() => {
                if let Some(st) = self.display.as_mut() {
                    st.owe(4, true);
                }
                ctl_lane::get_auth(port, &token, ctl_lane::DISP_MAPS, display_api::MAPS_STATUS_PATH);
            }
            _ => {}
        }
    }

    fn reload_weather(&mut self) {
        self.weather = None;
        self.load_display_card(3);
    }

    fn reload_maps(&mut self) {
        self.maps = None;
        self.load_display_card(4);
    }

    /// One `postSettings()` patch, with `applySettings` ALREADY run (`control-navigation.js:31`):
    /// the card paints the new value now, the POST follows on the lane, and a refusal restores the
    /// pre-apply snapshot (`control_display_adopt::patch`).
    fn save(&mut self, patch: serde_json::Map<String, Value>, weather: bool) {
        let before = Box::new(self.settings.clone());
        crate::kiosk::apps::control_display::apply(self, &patch);
        let tok = self.token();
        if ctl_lane::post_settings(self.port, tok.as_deref(), ctl_lane::DISP_PATCH, patch, self.settings.clone())
            && let Some(st) = self.display.as_mut() {
                st.park(ctl_lane::DISP_PATCH, After::Patch { before, weather });
            }
    }

    /// One Display-card press.
    pub(crate) fn display_tap(&mut self, tag: &str, now_ms: i64) -> Act {
        self.write_error.clear();
        match tag {
            "wx:refresh" => self.reload_weather(),
            "wx:monitor" => {
                let mut alerts = self.settings.raw.get("weatherAlerts").cloned().unwrap_or(json!({}));
                let on = alerts.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                if let Value::Object(m) = &mut alerts {
                    m.insert("enabled".into(), json!(!on));
                    m.insert("refreshMinutes".into(), json!(5));
                }
                let mut p = serde_json::Map::new();
                p.insert("weatherAlerts".into(), alerts);
                self.commit(p, true);
            }
            "wx:mute" => {
                let until = self.settings.raw.get("alertsMutedUntil").and_then(Value::as_i64).unwrap_or(0);
                let muted = until > now_ms;
                let mut p = serde_json::Map::new();
                p.insert("alertsMutedUntil".into(), json!(if muted { 0 } else { now_ms + 12 * 3_600_000 }));
                self.commit(p, true);
                self.muted_label = if muted { String::new() } else { mute_label(now_ms + 12 * 3_600_000) };
            }
            "wx:standard" | "wx:expanded" => {
                let mode = if tag.ends_with("standard") { "standard" } else { "expanded" };
                if self.settings.weather_detail_mode == mode {
                    return Act::None;
                }
                let mut p = serde_json::Map::new();
                let expanded = mode == "expanded";
                p.insert("weatherDetailMode".into(), json!(mode));
                p.insert("showUV".into(), json!(expanded));
                p.insert("showAQI".into(), json!(expanded));
                self.commit(p, true);
            }
            "wx:private" => {
                let on = self.settings.raw.get("allowPrivateWxApi").and_then(Value::as_bool).unwrap_or(false);
                let mut p = serde_json::Map::new();
                p.insert("allowPrivateWxApi".into(), json!(!on));
                self.commit(p, true);
            }
            // `previewAlertBanner()` then `closeCtrl()` (`:138`).
            "wx:preview" => {
                self.preview = Some(now_ms + 15_000);
                self.close();
                return Act::Close;
            }
            "map:interactive" => {
                let on = self.settings.raw.get("showInteractiveMaps").and_then(Value::as_bool).unwrap_or(false);
                let mut p = serde_json::Map::new();
                p.insert("showInteractiveMaps".into(), json!(!on));
                self.commit(p, false);
                self.reload_maps();
            }
            // FX108: the `Cache details` disclosure toggle — the painter grows the frame when
            // open and lays no body when closed (the capture's rows are layout-only).
            "map:details" => {
                self.mapcache_details_open = !self.mapcache_details_open;
            }
            "map:prewarm" => {
                let body = prewarm_body(now_ms, &self.settings);
                self.post(display_api::MAPS_PREWARM_PATH, &body);
            }
            "map:cleanup" => self.post(display_api::MAPS_CLEANUP_PATH, &json!({})),
            "map:clear-images" => self.post(display_api::MAPS_CLEAR_PATH, &json!({})),
            "map:clear-tiles" => self.post(display_api::MAPS_CLEAR_PATH, &json!({ "clearTiles": true })),
            "map:clear-all" => self.post(display_api::MAPS_CLEAR_PATH, &json!({ "clearGeocodes": true, "clearProvider": true, "clearTiles": true })),
            "scr:off" => self.post(display_api::DISPLAY_OFF_PATH, &json!({})),
            "scr:on" => self.post(display_api::DISPLAY_ON_PATH, &json!({})),
            "scr:night" => {
                let on = match self.settings.raw.get("nightDimEnabled") {
                    Some(Value::Bool(b)) => *b,
                    _ => true, // `!== false` (`control-navigation.js:54`)
                };
                let mut p = serde_json::Map::new();
                p.insert("nightDimEnabled".into(), json!(!on));
                self.commit(p, false);
            }
            "scr:sched" => {
                let on = self.settings.raw.get("displaySleepEnabled").and_then(Value::as_bool).unwrap_or(false);
                let mut p = serde_json::Map::new();
                p.insert("displaySleepEnabled".into(), json!(!on));
                self.commit(p, false);
            }
            // `showInlineTimeEditor(key)` (`:64`): the current value seeds the field.
            "scr:off-time" | "scr:on-time" => {
                let key = if tag.ends_with("off-time") { "displaySleepOff" } else { "displaySleepOn" };
                let cur = self.settings.raw.get(key).and_then(Value::as_str).unwrap_or(if key.ends_with("Off") { "22:30" } else { "06:00" }).to_string();
                self.time_edit = Some(key.to_string());
                self.time_value = cur;
            }
            _ if tag.starts_with("scr:step:") => {
                let Some((which, by)) = tag["scr:step:".len()..].split_once(':') else { return Act::None };
                let (key, or) = if which == "off" { ("displaySleepOff", "22:30") } else { ("displaySleepOn", "06:00") };
                let cur = self.settings.raw.get(key).and_then(Value::as_str).filter(|t| valid_time(t)).unwrap_or(or);
                let (h, m) = cur.split_once(':').unwrap_or(("0", "0"));
                let at = h.parse::<i64>().unwrap_or(0) * 60 + m.parse::<i64>().unwrap_or(0) + by.parse::<i64>().unwrap_or(0);
                let at = at.rem_euclid(1440);
                let mut p = serde_json::Map::new();
                p.insert(key.into(), json!(format!("{:02}:{:02}", at / 60, at % 60)));
                self.commit(p, false);
            }
            "scr:cancel" => {
                self.time_edit = None;
                self.time_value.clear();
            }
            // `Save` (`:70`): the JS regex is `/^([01]?\d|2[0-3]):[0-5]\d$/`, and a miss shows
            // `Use HH:MM, e.g. 22:30` and re-opens the keyboard instead of writing.
            "scr:save" => {
                let Some(key) = self.time_edit.clone() else { return Act::None };
                if !valid_time(&self.time_value) {
                    self.msg = "Use HH:MM, e.g. 22:30".into();
                    return Act::Rebuild;
                }
                let mut p = serde_json::Map::new();
                p.insert(key, json!(self.time_value));
                self.commit(p, false);
                self.time_edit = None;
                self.time_value.clear();
            }
            _ => return Act::None,
        }
        if self.write_error.is_empty() {
            Act::Rebuild
        } else {
            self.msg = std::mem::take(&mut self.write_error);
            Act::Rebuild
        }
    }

    /// `postSettings()`: the card repaints at once; a failure reverts on the answer (`:56-60`).
    fn commit(&mut self, patch: serde_json::Map<String, Value>, reload_weather: bool) {
        // `loadWeather()` follows the SAVE's resolution (`control-display-weather.js:52`), so the
        // adopt arm re-reads the weather card when this patch succeeds.
        self.save(patch, reload_weather);
    }

    /// One plain POST on the lane (`/api/maps/*`, `/api/display/off|on`). The answer's arm reloads
    /// the maps card or announces the screen change (`control_display_adopt`).
    fn post(&mut self, path: &str, body: &Value) {
        let tok = self.token();
        let port = self.port();
        let raw = body.to_string();
        let (site, after) = if path.starts_with("/api/maps/") {
            (ctl_lane::DISP_MAPSW, After::Maps)
        } else if path.ends_with("/off") {
            (ctl_lane::DISP_OFF, After::Off { announce: true })
        } else {
            (ctl_lane::DISP_ON, After::On)
        };
        let ok = ctl_lane::post_plain(port, tok.as_deref(), site, path, &raw);
        if ok
            && let Some(st) = self.display.as_mut() {
                st.park(site, after);
            }
    }

    /// The tab the console is on (kept for the callers that route a card press by page).
    pub fn page(&self) -> Tab {
        self.tab
    }
}

/// `POST /api/maps/prewarm`'s body (`control-cache.js:78`): the trailing-14-day to leading-90-day
/// window, snapped to LOCAL midnight by `new Date(y,m,d-N)`; `limit` is the profile's cap
/// (`enhanced 48 / balanced 32 / lite 12`, `:95`).
pub fn prewarm_body(now_ms: i64, st: &crate::data::model::Settings) -> Value {
    let zone = crate::time::tz::Zone::load_default();
    let t = zone.local(now_ms);
    let off = t.offset;
    let day = 86_400_000i64;
    let today = (now_ms.div_euclid(day)) * day - off * 1000;
    let profile = st.profile.to_lowercase();
    let limit = match profile.as_str() {
        "enhanced" | "maximum" => 48,
        "balanced" => 32,
        _ => 12,
    };
    let interactive = st.raw.get("showInteractiveMaps").and_then(Value::as_bool).unwrap_or(false);
    json!({
        "windowStart": today - 14 * day,
        "windowEnd": today + 90 * day,
        "limit": limit,
        "eventMaps": true,
        "interactiveMaps": interactive
    })
}

/// The JS's `HH:MM` test (`control-navigation.js:70`), including its acceptance of a one-digit hour.
/// `Muted until 21:40`, in the device's own zone.
pub fn mute_label(until_ms: i64) -> String {
    let l = crate::time::tz::Zone::load_default().local(until_ms);
    format!("Muted until {:02}:{:02}", l.hour, l.min)
}

pub fn valid_time(v: &str) -> bool {
    let b = v.as_bytes();
    let (hh, mm) = match b.len() {
        5 => (&v[0..2], &v[3..5]),
        4 if b[1] == b':' => (&v[0..1], &v[2..4]),
        _ => return false,
    };
    if b[b.len() - 3] != b':' {
        return false;
    }
    hh.parse::<u32>().is_ok_and(|h| h <= 23) && mm.len() == 2 && mm.parse::<u32>().is_ok_and(|m| m <= 59) && hh.chars().all(|c| c.is_ascii_digit())
}

impl Control {
    /// `requestDisplaySleep()` (`settings-display-sleep.js:49-56`): `POST /api/display/off {}` — a
    /// PUBLIC route (`http_routes_post.go:192`), so no token is attached.
    ///
    /// FX57: FIRE AND FORGET, submitted BEFORE the caller closes the console — the close bumps the
    /// lane, which only drops the ANSWER; the request itself is already on the worker and still
    /// reaches the server. 1.5.26's `await api(...)` then `closeCtrl()` (`control-system-actions.js:123-125`)
    /// paints nothing between the two, so nothing here waits for it either.
    pub(crate) fn screen_off(&mut self) {
        ctl_lane::post_plain(self.port, None, ctl_lane::DISP_OFF, display_api::DISPLAY_OFF_PATH, "{}");
    }
}
