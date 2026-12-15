//! One-call dashboard data load from the local control server (S1).
//!
//! `load_dashboard(port)` fetches exactly the resources the 1.5.26 web UI loads for the main
//! dashboard (provenance table in `app/ui/js`: settings → `settings-runtime.js:309`
//! (`config/settings.json`); weather → `weather-sources.js:84` (`/api/weather`); AQI →
//! `weather.js:33` (`/api/weather/aqi`); calendar manifest → `data-sources.js:35`; events →
//! `event-cache.js:42` (`cache/events.cache.json` — PRIMARY, ICS client-side parsing is only
//! its fallback); the four message feeds named in `tools/capture/scenes_boot.js:33-34`;
//! family board → `family-board-footer.js:45`; todo dock → `lists-dock.js:146`; health →
//! `display-health.js:121`).
//!
//! Per the web UI's own behaviour, NO source is fatal: a fetch, HTTP, or parse failure keeps a
//! non-fatal error entry (visible via `errors`) and leaves that section at its default/empty
//! value in THIS load. The live loop then [`DashboardData::carry_forward`]s every failed section
//! from the last accepted load before adopting it — the web UI never clears a section on a failed
//! fetch either (`loadSettings` skips `applySettings`, `loadEventsCache` returns null and the
//! ICS/last-known path keeps the calendar, `checkTheme` returns on `!probe.ok`), so one missed
//! request can no longer blank the calendar or reset the settings for a whole refresh interval.

use serde_json::Value;

use super::http::{get, get_full};
use super::model::{Aqi, CalendarEntry, EventsCache, FamilyBoard, Health, Messages, Settings, TodoDock, Weather};

/// Every source one [`load_dashboard`] reads, by the `SourceError::source` name it reports
/// under. `config` is `config/config.local.js` (theme / demo / pause): only a TRANSIENT failure
/// is reported there — a 404 is the normal "no local config" answer.
pub const SOURCES: &[&str] = &[
    "config", "settings", "weather", "aqi", "calendars", "events", "compliments", "message-cache",
    "temp-messages", "scheduled-messages", "family-board", "todo-dock", "health", "birthdays",
];

/// Static/config JSON is small; the events cache is the only big document.
const CAP_SMALL: usize = 256 * 1024;
const CAP_LARGE: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct SourceError {
    pub source: &'static str,
    pub detail: String,
}

/// Everything the main dashboard renders, in the typed shapes the Rust layout modules take.
#[derive(Debug, Clone)]
pub struct DashboardData {
    /// The ACTIVE dashboard theme slug, read from `config/config.local.js` exactly where the
    /// web UI reads it (`config-runtime.js` `checkTheme`); `"basic"` when the file is missing,
    /// unreadable or has no usable `theme` key. An UNKNOWN slug stays verbatim here — the
    /// painter maps unknown to `basic` (same fallback as 1.5.26's `:root` palette).
    pub theme: String,
    /// `demoMode` from the same `config/config.local.js` (`config-runtime.js:99-101`). `false`
    /// when the file is missing or the key is absent/falsy — the shipped resting state.
    pub demo: bool,
    /// `pauseWhileOpen` from the same `config/config.local.js` (`config-defaults.js:89` ships
    /// **true**; `config-runtime.js:73-87` copies the key at `:83`). The JS gates with
    /// `CONFIG.pauseWhileOpen !== false`, so only the literal `false` turns the hold off — see
    /// [`super::themeconfig::parse_pause_while_open`]. Missing file/key ⇒ the shipped `true`.
    pub pause_while_open: bool,
    pub settings: Settings,
    pub weather: Weather,
    pub aqi: Aqi,
    pub calendars: Vec<CalendarEntry>,
    pub events: EventsCache,
    pub messages: Messages,
    pub family_board: FamilyBoard,
    pub todo_dock: TodoDock,
    /// T5-dock: the dock's interaction state (`expanded`, selected slot). UI state, not fetched —
    /// the live loop writes it on a tap and the scene builder folds it into the dock document.
    pub dock_ui: super::todo_dock_ui::DockUi,
    pub health: Health,
    /// `GET /api/birthdays` — the installer list (`data-sources.js:13-14`); expanded into the
    /// calendar's synthetic all-day events by `kiosk::scene::chip_events`, gated on
    /// `settings.show_birthdays_on_calendar`.
    pub birthdays: Vec<super::birthdays::Birthday>,
    pub errors: Vec<SourceError>,
}

impl Default for DashboardData {
    /// Every source starts empty. `pause_while_open` is the ONE config value whose SHIPPED default
    /// is ON (`CONFIG.pauseWhileOpen: true`, `config-defaults.js:89`), so a kiosk that never
    /// fetched `config.local.js` still holds its work under an open surface, like the web UI.
    fn default() -> Self {
        DashboardData {
            theme: String::new(),
            demo: false,
            pause_while_open: true,
            settings: Settings::default(),
            weather: Weather::default(),
            aqi: Aqi::default(),
            calendars: Vec::new(),
            events: EventsCache::default(),
            messages: Messages::default(),
            family_board: FamilyBoard::default(),
            todo_dock: TodoDock::default(),
            dock_ui: Default::default(),
            health: Health::default(),
            birthdays: Vec::new(),
            errors: Vec::new(),
        }
    }
}

pub fn load_dashboard(port: u16) -> DashboardData {
    let mut d = DashboardData::default();
    d.theme = "basic".to_string();

    // F3a2: the ACTIVE theme, read from the same file the web UI's checkTheme() polls
    // (`config/config.local.js`, boot.js:122 re-runs it every 60 s; the native loader re-reads
    // it at every calendar/weather refresh boundary — same cadence as every other source).
    // PRIVACY: that file carries home coordinates; only the `theme:` slug is ever taken from
    // it, and a missing/404 file is NORMAL (the web UI loads fine without it) so no error is
    // recorded — `theme` simply stays "basic".
    // A 404 is the normal "no local config" answer (defaults, no error). Anything else that is not
    // a 200 — a refused/timed-out connection, a 5xx — is TRANSIENT: it is reported as `config`, so
    // `carry_forward` keeps the theme the screen already shows instead of flashing to `basic`.
    let local = match get_full(port, "/config/config.local.js", CAP_SMALL) {
        Ok(r) if r.status == 200 => Some(r.body),
        Ok(r) if r.status == 404 => None,
        Ok(r) => { push(&mut d.errors, "config", format!("HTTP {}", r.status)); None }
        Err(e) => { push(&mut d.errors, "config", e.to_string()); None }
    };
    if let Some(body) = local {
        let text = String::from_utf8_lossy(&body);
        if let Some(name) = super::themeconfig::parse_theme_name(&text) {
            d.theme = name;
        }
        d.demo = super::themeconfig::parse_demo_mode(&text).unwrap_or(false);
        // F27b-2: `CONFIG.pauseWhileOpen !== false` — absent ⇒ the shipped `true`.
        d.pause_while_open = super::themeconfig::parse_pause_while_open(&text).unwrap_or(true);
    }

    if let Some(v) = fetch(&mut d.errors, "settings", port, "/config/settings.json", CAP_SMALL) {
        d.settings = Settings::from_value(&v);
    }
    if let Some(v) = fetch(&mut d.errors, "weather", port, "/api/weather", CAP_LARGE) {
        d.weather = Weather::from_value(&v);
    }
    if let Some(v) = fetch(&mut d.errors, "aqi", port, "/api/weather/aqi", CAP_SMALL) {
        d.aqi = Aqi::from_value(&v);
    }
    if let Some(v) = fetch(&mut d.errors, "calendars", port, "/calendars/calendars.json", CAP_SMALL) {
        d.calendars = v.as_array().cloned().unwrap_or_default().into_iter().filter(|c| c.get("url").and_then(Value::as_str).is_some()).map(calendar_entry).collect();
    }
    if let Some(v) = fetch(&mut d.errors, "events", port, "/cache/events.cache.json", CAP_LARGE) {
        // The browser treats any other version as unusable (event-cache.js:54) — mirror that.
        // ONE parse: this is the biggest document the loader reads (137 KB on the rig device),
        // and parsing it twice doubled the cold-refresh cost for nothing.
        let cache = EventsCache::from_value(&v);
        if cache.version == 11 {
            d.events = cache;
        } else {
            push(&mut d.errors, "events", format!("events.cache.json version {} != 11", cache.version));
        }
    }
    if let Some(v) = fetch(&mut d.errors, "compliments", port, "/config/compliments.json", CAP_SMALL) {
        d.messages = Messages::compliments_from_value(&v);
    }
    if let Some(v) = fetch(&mut d.errors, "message-cache", port, "/config/message-cache.json", CAP_SMALL) {
        Messages::message_cache_from_value(&v, &mut d.messages);
    }
    if let Some(v) = fetch(&mut d.errors, "temp-messages", port, "/config/temp-messages.json", CAP_SMALL) {
        d.messages.temp_items = v.as_array().cloned().unwrap_or_default();
    }
    if let Some(v) = fetch(&mut d.errors, "scheduled-messages", port, "/config/scheduled-messages.json", CAP_SMALL) {
        d.messages.scheduled_items = v.as_array().cloned().unwrap_or_default();
    }
    if let Some(v) = fetch(&mut d.errors, "family-board", port, "/api/family-board/summary", CAP_SMALL) {
        d.family_board = FamilyBoard::from_value(&v);
    }
    if let Some(v) = fetch(&mut d.errors, "todo-dock", port, "/api/todo/dock", CAP_SMALL) {
        d.todo_dock = TodoDock { raw: v };
    }
    if let Some(v) = fetch(&mut d.errors, "health", port, "/api/health", CAP_SMALL) {
        d.health = Health::from_value(&v);
    }
    if let Some(v) = fetch(&mut d.errors, "birthdays", port, "/api/birthdays", CAP_SMALL) {
        d.birthdays = super::birthdays::Birthday::list_from_value(&v);
    }
    d
}

impl DashboardData {
    /// Keep the last accepted value of every section whose source FAILED in this load (`errors`),
    /// so a transient miss repaints the previous data instead of an empty/default section. The
    /// error entries stay: staleness (`control_feed::fresh_of`) still sees the miss. `prev` is
    /// the last ACCEPTED load (`DashboardData::default()` before the first one, which carries
    /// nothing forward).
    pub fn carry_forward(&mut self, prev: &DashboardData) {
        let failed = |name: &str| self.errors.iter().any(|e| e.source == name);
        if failed("config") {
            if !prev.theme.is_empty() { self.theme = prev.theme.clone(); }
            self.demo = prev.demo;
            self.pause_while_open = prev.pause_while_open;
        }
        if failed("settings") { self.settings = prev.settings.clone(); }
        if failed("weather") { self.weather = prev.weather.clone(); }
        if failed("aqi") { self.aqi = prev.aqi.clone(); }
        if failed("calendars") { self.calendars = prev.calendars.clone(); }
        if failed("events") { self.events = prev.events.clone(); }
        if failed("compliments") {
            self.messages.compliment_texts = prev.messages.compliment_texts.clone();
            self.messages.compliment_total = prev.messages.compliment_total;
            self.messages.raw_compliments = prev.messages.raw_compliments.clone();
        }
        if failed("message-cache") {
            self.messages.cache_items = prev.messages.cache_items.clone();
            self.messages.cache_generated_at = prev.messages.cache_generated_at;
            self.messages.raw_message_cache = prev.messages.raw_message_cache.clone();
        }
        if failed("temp-messages") { self.messages.temp_items = prev.messages.temp_items.clone(); }
        if failed("scheduled-messages") { self.messages.scheduled_items = prev.messages.scheduled_items.clone(); }
        if failed("family-board") { self.family_board = prev.family_board.clone(); }
        if failed("todo-dock") { self.todo_dock = prev.todo_dock.clone(); }
        if failed("health") { self.health = prev.health.clone(); }
        if failed("birthdays") { self.birthdays = prev.birthdays.clone(); }
    }
}

fn fetch(errors: &mut Vec<SourceError>, source: &'static str, port: u16, path: &str, cap: usize) -> Option<Value> {
    let body = match get(port, path, cap) {
        Ok(b) => b,
        Err(e) => {
            push(errors, source, e.to_string());
            return None;
        }
    };
    match serde_json::from_slice(&body) {
        Ok(v) => Some(v),
        Err(e) => {
            push(errors, source, format!("json: {e}"));
            None
        }
    }
}

fn push(errors: &mut Vec<SourceError>, source: &'static str, detail: impl Into<String>) {
    errors.push(SourceError { source, detail: detail.into() });
}

fn calendar_entry(c: Value) -> CalendarEntry {
    CalendarEntry {
        url: super::model::get_str(&c, "url", ""),
        name: super::model::get_str(&c, "name", ""),
        color: super::model::get_str(&c, "color", ""),
        tag: super::model::get_str(&c, "tag", ""),
        owner: super::model::get_str(&c, "owner", ""),
    }
}

/// One line per source for the `data-probe` CLI: `name<TAB>state<TAB>detail`.
pub fn summary_lines(d: &DashboardData) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = |name: &str, ok: bool, detail: String| out.push(format!("{name}\t{}\t{detail}", if ok { "ok" } else { "ERR" }));
    let failed = |srcs: &[&str]| d.errors.iter().any(|e| srcs.contains(&e.source));
    line("theme", !failed(&["theme"]), format!("active={}", d.theme));
    line("demo", !failed(&["demo"]), format!("on={}", d.demo));
    line("settings", !failed(&["settings"]), format!("profile={} clock24={} weeksBelow={}", d.settings.profile, d.settings.clock24, d.settings.weeks_below));
    line("weather", !failed(&["weather"]), format!("days={} current={}", d.weather.daily.time.len(), d.weather.current.is_some()));
    line("aqi", !failed(&["aqi"]), format!("us_aqi={:?}", d.aqi.us_aqi));
    line("calendars", !failed(&["calendars"]), format!("count={}", d.calendars.len()));
    line("events", !failed(&["events"]), format!("version={} count={}", d.events.version, d.events.events.len()));
    line("messages", !failed(&["compliments", "message-cache", "temp-messages", "scheduled-messages"]), format!("compliments={} cacheItems={} temp={} scheduled={}", d.messages.compliment_texts.len(), d.messages.cache_items.len(), d.messages.temp_items.len(), d.messages.scheduled_items.len()));
    line("family-board", !failed(&["family-board"]), format!("urgentCount={:?}", d.family_board.urgent_count));
    line("todo-dock", !failed(&["todo-dock"]), format!("keys={}", d.todo_dock.raw.as_object().map_or(0, |m| m.len())));
    line("health", !failed(&["health"]), format!("warnings={}", d.health.warnings.len()));
    for e in &d.errors {
        out.push(format!("{}\tERR\t{}", e.source, e.detail));
    }
    out
}
