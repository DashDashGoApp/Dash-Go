//! F22d — the Display page's LIVE half: the three lazy card bodies' reads and writes, kept out of
//! `apps/control.rs` (the 400-line guard) as free functions over the public console state.
//!
//! Reads (`control-theme.js:4`, `control-visual-style.js:13,35`, `control-display-weather.js:12-13`):
//! the Theme card is the only one that GETs — `GET /api/themes` — and the other two read the
//! dashboard's own `config/settings.json`. Writes go through the ONE shared builder
//! (`data::settings_post`, 1.5.26's `postSettings`) except the Theme card's own three routes
//! (`POST /api/theme`, `/api/seasonal`, `/api/theme/base`, `control-theme.js:90,105,114`).
//!
//! FX57: every read and write here leaves on the console's request lane. The SETTINGS PATCH keeps
//! 1.5.26's own order — `applySettings(patch)` runs BEFORE `postSettings()` (`control-navigation.js:31`,
//! `control-display-weather.js:17-19`) — so the card repaints with the new value at once; the
//! snapshot taken before the apply is the REVERT the answer's failure arm restores
//! (`Control::settings_before`). `postSettings` itself swallows a failed save
//! (`settings-runtime.js:365`), but the console's own `ctrlSaveProfileOwned` callers paint the
//! error and re-render, which is the contract encoded here.
use serde_json::{Map, Value};

use crate::data::model::Settings;
use crate::kiosk::apps::control::{Act, Control};
use crate::kiosk::apps::control_pages::ctl_lane::{self, Site};
use crate::scene_build::control_display::DisplayModel;

/// What a Display request owes once ITS OWN answer lands (`control_display_adopt`).
#[derive(Clone)]
pub enum After {
    /// `GET /api/themes` — a write's re-read. `reset_chosen` = the JS re-rendered, which re-seeds
    /// `chosen=t.current` (`control-theme.js:9`). `keep` is the LOCAL state the write already
    /// applied (`t.current=chosen`, `r.base`): the re-read's document is the server's own view and
    /// must not undo the swap the answer itself made.
    Themes { reset_chosen: bool, keep: Option<(Option<String>, Option<String>)> },
    /// One settings patch: the snapshot the failure arm reverts to, and whether
    /// `loadWeather()` follows a successful save (`control-display-weather.js:52`).
    Patch { before: Box<Settings>, weather: bool },
    /// A maps write: `renderCtrlCache`'s own re-read follows it (`control-cache.js:74-82`).
    Maps,
    /// `Apply` — `Theme applied: <label>` (`:91-96`).
    ThemeApply { label: String },
    /// The seasonal toggle — the RESPONSE's `enabled` picks the line (`:102-111`).
    Seasonal { want: bool },
    /// `Use selected theme as seasonal base` (`:112-122`).
    Base { chosen: String },
    /// `requestDisplaySleep()` — announce (the Display card) or stay silent (the Overview closes).
    Off { announce: bool },
    /// `requestDisplayWake()`.
    On,
}

/// The three Display cards' live state: the theme catalogue. The settings document itself lives on
/// `Control::settings` (the ONE store the whole console writes through, `data::settings_post`).
pub struct DisplayState {
    pub themes: Vec<String>,
    /// `t.current` — the server's active theme, the one the `cur` card paints (`:30`).
    pub current: String,
    /// `CURRENT_THEME` — the theme the console has APPLIED, which the guard compares (`:85`) and
    /// the intro line's `Active:` reads (`:117`). Seeded from `current`, moved by a write.
    pub applied: String,
    /// `chosen` — the previewed card (`:9`), seeded to `current` and reset by a re-render.
    pub chosen: String,
    pub base: String,
    pub seasonal: bool,
    /// `GET /api/fonts/status` showed `rounded`/`readable` downloaded (`settings-runtime.js:33`).
    pub fonts_ready: bool,
    /// FX66-3: `CTRL_DASHBOARD_TYPOGRAPHY_TARGET` (`control-dashboard-typography.js:12`) — which of the
    /// four `DASHBOARD_TYPOGRAPHY_TARGETS` the picker has selected. Console state that outlives a
    /// repaint; 0 (`calendar`) is the page's initial value.
    pub typo_target: usize,
    /// FX63-1: card `i`'s body is still owed to the read its first open sent (`1 << i`). Each bit is
    /// cleared by the answer that PAINTS that card's body (`control_display_adopt`), which is also
    /// the frame the arrival focus is re-run on (`Session::owed_card`).
    pub owed: u8,
    /// FX57: the lines owed to requests still out, keyed by the site they were submitted on.
    pub pending: Vec<(Site, After)>,
}

impl Default for DisplayState {
    fn default() -> DisplayState {
        DisplayState {
            themes: Vec::new(),
            current: "basic".into(),
            applied: "basic".into(),
            chosen: "basic".into(),
            base: "basic".into(),
            seasonal: false,
            fonts_ready: false,
            typo_target: 0,
            owed: 0,
            pending: Vec::new(),
        }
    }
}

impl DisplayState {
    /// The painter's view of this state plus the console's settings document.
    pub fn spec<'a>(&'a self, settings: &'a Settings) -> DisplayModel<'a> {
        DisplayModel { themes: &self.themes, current: &self.current, base: &self.base, seasonal: self.seasonal, settings, owed: self.owed, target: self.typo_target }
    }

    /// FX63-1: card `idx`'s first read went out (`owed`) / its answer landed.
    pub fn owe(&mut self, idx: usize, out: bool) {
        if idx >= 6 {
            return;
        }
        if out { self.owed |= 1 << idx } else { self.owed &= !(1 << idx) }
    }

    /// True while card `idx`'s body is still owed to a request in flight.
    pub fn is_owed(&self, idx: usize) -> bool {
        self.owed & (1 << idx) != 0
    }

    /// Park the line `site`'s answer owes (one slot per site: the lane is FIFO per key).
    pub fn park(&mut self, site: Site, after: After) {
        self.pending.retain(|(s, _)| *s != site);
        if self.pending.len() >= 12 {
            self.pending.remove(0);
        }
        self.pending.push((site, after));
    }

    pub fn take(&mut self, site: Site) -> Option<After> {
        let i = self.pending.iter().position(|(s, _)| *s == site)?;
        Some(self.pending.remove(i).1)
    }
}

/// `GET /api/themes` — the shape `renderCtrlThemeData` reads (`control-theme.js:9-11`).
pub(crate) fn themes_of(v: &Value) -> Option<(Vec<String>, String, String, bool)> {
    let list: Vec<String> = v.get("themes").and_then(Value::as_array)?.iter().filter_map(|e| e.as_str().map(str::to_string)).collect();
    let current = v.get("current").and_then(Value::as_str).unwrap_or("basic").to_string();
    let base = match v.get("base").and_then(Value::as_str) {
        Some(b) if !b.is_empty() => b.to_string(),
        _ => "basic".to_string(),
    };
    let seasonal = v.get("seasonal").and_then(Value::as_bool).unwrap_or(false);
    Some((list, current, base, seasonal))
}

/// One press on the Display page. Returns the console action and, on a write failure, the text
/// `ctrlMsg` would show.
pub(crate) fn tap(c: &mut Control, tag: &str) -> (Act, Option<String>) {
    if let Some(rest) = tag.strip_prefix("sec:display:") {
        let idx = rest.parse::<usize>().unwrap_or(usize::MAX);
        let open = c.display_open != Some(idx);
        c.display_open = if open { Some(idx) } else { None };
        if open {
            load(c, idx);
        }
        return (Act::Rebuild, None);
    }
    // F27c: the Theme card's taps — `theme:pick:SLUG` previews, `theme:act:0|1|2` writes
    // (`control-theme.js:48-54,83-122`). They need only the catalogue, never the settings document.
    if tag.starts_with("theme:") {
        if c.display.is_none() {
            load(c, 0);
        }
        if c.display.is_none() {
            return (Act::None, None);
        }
        let act = match tag.strip_prefix("theme:pick:") {
            Some(slug) => {
                c.theme_pick(slug);
                Act::Rebuild
            }
            None => c.theme_act(tag),
        };
        return (act, None);
    }
    if c.display.is_none() {
        load(c, 2);
    }
    if c.display.is_none() {
        return (Act::None, None);
    }
    // FX66-3: the typography TARGET picker (`control-dashboard-typography.js:70`). `CTRL_…TARGET` is
    // console state; pressing the target already selected returns early (`if(id===…) return;`), any
    // other target repaints the editor against THAT target's size/weight/font keys.
    if let Some(rest) = tag.strip_prefix("typ:target:") {
        let Some(i) = rest.parse::<usize>().ok().filter(|i| *i < crate::scene_build::control_disp_type::TARGETS.len()) else {
            return (Act::None, None);
        };
        let cur = c.display.as_ref().map_or(0, |d| d.typo_target);
        if i == cur {
            return (Act::None, None);
        }
        if let Some(st) = c.display.as_mut() {
            st.typo_target = i;
        }
        return (Act::Rebuild, None);
    }
    let target = c.display.as_ref().map_or(0, |d| d.typo_target);
    let (patch, msg) = match patch_for(tag, &c.settings, target) {
        Some(v) => v,
        None => return (Act::None, None),
    };
    let Some(patch) = patch else {
        return (Act::Rebuild, msg);
    };
    // `applySettings(patch)` FIRST (`control-navigation.js:31`): the card repaints with the new
    // value now and the POST follows on the lane. The pre-apply snapshot is the revert.
    let before = Box::new(c.settings.clone());
    apply(c, &patch);
    let (port, token) = (c.port(), c.token());
    let weather = false;
    if ctl_lane::post_settings(port, token.as_deref(), ctl_lane::DISP_PATCH, patch, c.settings.clone())
        && let Some(st) = c.display.as_mut() {
            st.park(ctl_lane::DISP_PATCH, After::Patch { before, weather });
        }
    (Act::Rebuild, None)
}

/// `applySettings({...})`: the settings document the painter derives from moves NOW.
pub(crate) fn apply(c: &mut Control, patch: &Map<String, Value>) {
    let mut raw = c.settings.raw.clone();
    if let Value::Object(m) = &mut raw {
        for (k, v) in patch.iter() {
            m.insert(k.clone(), v.clone());
        }
    }
    c.settings = Settings::from_value(&raw);
}

/// The theme-card writes and the settings patches one tag stands for. `Ok(None)` = nothing to send.
/// `target` is the typography picker's selected `DASHBOARD_TYPOGRAPHY_TARGETS` index (FX66-3).
#[allow(clippy::type_complexity)]
fn patch_for(tag: &str, settings: &Settings, target: usize) -> Option<(Option<Map<String, Value>>, Option<String>)> {
    if let Some(rest) = tag.strip_prefix("vis:icon:") {
        let mut m = Map::new();
        m.insert("weatherIconStyle".into(), Value::String(rest.into()));
        return Some((Some(m), None));
    }
    if let Some(rest) = tag.strip_prefix("vis:decor:") {
        let mut m = Map::new();
        m.insert("seasonalDecor".into(), Value::String(rest.into()));
        return Some((Some(m), None));
    }
    if let Some(rest) = tag.strip_prefix("typ:clock:") {
        let mut m = Map::new();
        match rest {
            // `CONFIG.clock24=!CONFIG.clock24` (`control-display-weather.js:17`).
            "0" => m.insert("clock24".into(), Value::Bool(!settings.clock24)),
            // `tempUnit` flips between the two units (`:18`).
            "1" => m.insert("tempUnit".into(), Value::String(if settings.temp_unit == "celsius" { "fahrenheit" } else { "celsius" }.into())),
            // `ctrlSaveProfileOwned("showSeconds", !secondsOn, …)` (`:19`).
            _ => m.insert("showSeconds".into(), Value::Bool(!settings.show_seconds)),
        };
        return Some((Some(m), None));
    }
    // The typography rows patch one of the SELECTED target's three keys
    // (`saveDashboardTypographyChoice(target,dimension,value)`, `control-dashboard-typography.js:30-38`).
    if let Some(rest) = tag.strip_prefix("typ:") {
        let (kind, idx) = rest.split_once(':')?;
        let idx: usize = idx.parse().ok()?;
        let t = crate::scene_build::control_disp_type::TARGETS.get(target)?;
        let (key, value) = match kind {
            "size" => (t.keys.0, Value::from(t.sizes.get(idx)?.0)),
            "weight" => (t.keys.1, Value::from(t.weights.get(idx)?.0)),
            "font" => (t.keys.2, Value::String(["system", "rounded", "default", "readable", "mono"].get(idx)?.to_string())),
            _ => return None,
        };
        let mut m = Map::new();
        m.insert(key.into(), value);
        return Some((Some(m), None));
    }
    Some((None, None))
}

/// The lazy body's read, run the first time its card opens (`control-lazy-loader.js`).
pub(crate) fn load(c: &mut Control, idx: usize) {
    let (port, token) = (c.port(), c.token());
    // The card's BODY exists from this press on (`data-lazy` builds it on the first toggle), with
    // no catalogue yet — 1.5.26's own loading frame. The lane's one-per-site key is the `data-loaded`
    // latch: a re-open while the read is out dials nothing.
    let st = c.display.get_or_insert_with(DisplayState::default);
    // FX63-1: the card's body is owed from this press until the answer that paints it
    // (`control_display_adopt` clears the bit) — the window 1.5.26 paints its PRE-ANSWER body in.
    st.owe(idx, true);
    if idx == 0 {
        ctl_lane::get_auth(port, &token.unwrap_or_default(), ctl_lane::DISP_THEMES, "/api/themes");
    } else {
        // A card's body reads the settings document, so its first open seeds the console's ONE
        // store (`loadSettings`, settings-runtime.js:307-312) — sections 1-6 all write through it.
        ctl_lane::get_plain(port, None, ctl_lane::DISP_CONFIG, "/config/settings.json");
    }
}

/// FX57: the answer half, split out for the 400-line guard.
#[path = "control_display_adopt.rs"]
pub(crate) mod adopt;
