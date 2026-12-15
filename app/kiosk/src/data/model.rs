//! Typed payloads for everything the main dashboard loads from the control server (S1).
//!
//! Only fields the dashboard layout actually reads get typed accessors (grep basis in the S1
//! report); the full raw JSON stays on each section as `raw` so later chunks (footer intents,
//! dock slots, health banners) can read more without re-fetching. Parsing is deliberately
//! total: a missing or wrong-typed field falls back to the web UI's config-defaults value
//! (`app/ui/js/config-defaults.js`), never an error — matching how the browser behaves.

use serde_json::Value;

pub(crate) fn get_str(v: &Value, k: &str, def: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or(def).to_string()
}
pub(crate) fn get_opt_str(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}
pub(crate) fn get_bool(v: &Value, k: &str, def: bool) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(def)
}
pub(crate) fn get_f64(v: &Value, k: &str, def: f64) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(def)
}
pub(crate) fn get_opt_f64(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64)
}
pub(crate) fn get_u64(v: &Value, k: &str, def: u64) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(def)
}
pub(crate) fn get_i64(v: &Value, k: &str, def: i64) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(def)
}
pub(crate) fn str_array(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|e| e.as_str().map(str::to_string)).collect()).unwrap_or_default()
}
pub(crate) fn value_array(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}
fn f64_array(v: &Value, k: &str) -> Vec<f64> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().map(|e| e.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default()
}
fn i64_array(v: &Value, k: &str) -> Vec<i64> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().map(|e| e.as_i64().unwrap_or(0)).collect()).unwrap_or_default()
}

/// `config/settings.json` — only the keys the dashboard layout modules consume. Defaults are
/// the shipped 1.5.26 config defaults (weeksBelow ships 10; the dev device runs 3).
#[derive(Debug, Clone)]
pub struct Settings {
    pub profile: String,
    pub clock24: bool,
    pub show_seconds: bool,
    pub weeks_above: u64,
    pub weeks_below: u64,
    pub first_day_of_week: u64,
    pub temp_unit: String,
    pub wind_unit: String,
    pub weather_forecast_max_days: u64,
    pub weather_detail_mode: String,
    pub show_uv: bool,
    pub show_aqi: bool,
    pub font_preset: String,
    pub clock_text_font: Option<String>,
    /// `clockTextSize` (settings-runtime.js:14) — the `clockSizes` row index; -2..=2 else 0.
    pub clock_text_size: i64,
    /// `clockTextWeight` (settings-runtime.js:14) — 400/500/600/700/800 else 600.
    pub clock_text_weight: u32,
    pub weather_text_font: Option<String>,
    pub message_typography_multiplier: f64,
    pub compliment_seconds: f64,
    pub compliment_fade_ms: u64,
    pub compliment_max_seconds: f64,
    /// `complimentWordThreshold` (config-defaults.js:42) — dwell extra starts above this.
    pub compliment_word_threshold: f64,
    /// `complimentExtraWordStep` / `complimentExtraSecondsPerStep` (config-defaults.js:43-44).
    pub compliment_extra_word_step: f64,
    pub compliment_extra_seconds_per_step: f64,
    pub refresh_cal_minutes: u64,
    pub refresh_wx_minutes: u64,
    pub stale_cal_hours: f64,
    pub show_birthdays_on_calendar: bool,
    /// `showIsoWeekNumbers` (settings-runtime.js:11) — ISO week badges on each row's first cell; default OFF.
    pub show_iso_week_numbers: bool,
    pub raw: Value,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profile: "balanced".into(), clock24: true, show_seconds: true,
            weeks_above: 2, weeks_below: 10, first_day_of_week: 0,
            temp_unit: "fahrenheit".into(),
            wind_unit: "mph".into(),
            weather_forecast_max_days: 16,
            weather_detail_mode: "expanded".into(),
            show_uv: true, show_aqi: true,
            // F3b-1 clock typography defaults (settings-runtime.js:14-15; see data/typography.rs).
            font_preset: "default".into(), clock_text_font: None, clock_text_size: 0, clock_text_weight: 600, weather_text_font: None,
            message_typography_multiplier: 1.0,
            compliment_seconds: 18.0,
            compliment_fade_ms: 750,
            compliment_max_seconds: 45.0,
            compliment_word_threshold: 10.0,
            compliment_extra_word_step: 8.0,
            compliment_extra_seconds_per_step: 2.0,
            refresh_cal_minutes: 10,
            refresh_wx_minutes: 30,
            stale_cal_hours: 48.0,
            show_birthdays_on_calendar: true,
            show_iso_week_numbers: false,
            raw: Value::Object(Default::default()),
        }
    }
}

impl Settings {
    /// `weatherIconStyle` exactly as 1.5.26 resolves it: `SETTINGS.weatherIconStyle ||
    /// CONFIG.weatherIconStyle || "soft"` (`weather-icons.js:74`, default `config-defaults.js:106`,
    /// Control picker `control-visual-style.js:13-18`); a missing/empty/unknown name falls back to
    /// `soft` (`settings-runtime.js:13,44-48`). The raw name is returned as-is (the five names);
    /// `scene_build::icons::Style::parse` applies the same fallback when building.
    pub fn weather_icon_style(&self) -> &str {
        match self.raw.get("weatherIconStyle") {
            Some(Value::String(s)) if matches!(s.as_str(), "soft" | "bold" | "outline" | "contrast" | "playful") => s.as_str(),
            _ => "soft",
        }
    }

    /// `(weeksAbove, weeksBelow)` clamped to the Control card ranges 0..=6 / 2..=16
    /// (app/ui/js/control-navigation.js:26-27); 1.5.26 defaults are 2 above / 10 below
    /// (config-defaults.js:27-28). The calendar plans `above + 1 + below` week rows.
    pub fn calendar_weeks(&self) -> (i64, i64) {
        (self.weeks_above.min(6) as i64, self.weeks_below.clamp(2, 16) as i64)
    }

    pub fn from_value(v: &Value) -> Self {
        let d = Self::default();
        let wd = super::wxdetail::resolve_wx_detail(v);
        Self {
            profile: get_str(v, "profile", &d.profile),
            clock24: get_bool(v, "clock24", d.clock24),
            show_seconds: get_bool(v, "showSeconds", d.show_seconds),
            weeks_above: get_u64(v, "weeksAbove", d.weeks_above),
            weeks_below: get_u64(v, "weeksBelow", d.weeks_below),
            first_day_of_week: get_u64(v, "firstDayOfWeek", d.first_day_of_week),
            temp_unit: get_str(v, "tempUnit", &d.temp_unit),
            wind_unit: get_str(v, "windUnit", &d.wind_unit),
            weather_forecast_max_days: get_u64(v, "weatherForecastMaxDays", d.weather_forecast_max_days),
            // `weatherDetailMode` is the switch; the legacy booleans are DERIVED from it (`settings-runtime.js:258-263`).
            weather_detail_mode: wd.0.clone(), show_uv: wd.1, show_aqi: wd.2,
            font_preset: get_str(v, "fontPreset", &d.font_preset),
            clock_text_font: get_opt_str(v, "clockTextFont"),
            // `dashboardTypographyNumber` (settings-runtime.js:62-71): out-of-table -> default.
            clock_text_size: v.get("clockTextSize").and_then(Value::as_i64).filter(|n| (-2..=2).contains(n)).unwrap_or(d.clock_text_size),
            clock_text_weight: match v.get("clockTextWeight").and_then(Value::as_u64) { Some(w @ (400 | 500 | 600 | 700 | 800)) => w as u32, _ => d.clock_text_weight },
            weather_text_font: get_opt_str(v, "weatherTextFont"),
            message_typography_multiplier: get_f64(v, "messageTypographyMultiplier", d.message_typography_multiplier),
            compliment_seconds: get_f64(v, "complimentSeconds", d.compliment_seconds),
            compliment_fade_ms: get_u64(v, "complimentFadeMs", d.compliment_fade_ms),
            compliment_max_seconds: get_f64(v, "complimentMaxSeconds", d.compliment_max_seconds),
            compliment_word_threshold: get_f64(v, "complimentWordThreshold", d.compliment_word_threshold),
            compliment_extra_word_step: get_f64(v, "complimentExtraWordStep", d.compliment_extra_word_step),
            compliment_extra_seconds_per_step: get_f64(v, "complimentExtraSecondsPerStep", d.compliment_extra_seconds_per_step),
            refresh_cal_minutes: get_u64(v, "refreshCalMinutes", d.refresh_cal_minutes),
            refresh_wx_minutes: get_u64(v, "refreshWxMinutes", d.refresh_wx_minutes),
            stale_cal_hours: get_f64(v, "staleCalHours", d.stale_cal_hours),
            show_birthdays_on_calendar: get_bool(v, "showBirthdaysOnCalendar", d.show_birthdays_on_calendar),
            show_iso_week_numbers: get_bool(v, "showIsoWeekNumbers", d.show_iso_week_numbers),
            raw: v.clone(),
        }
    }
}

/// Now-weather fields the sidebar paints (the V3/V4 fixture `wx.current` shape — the raw
/// open-meteo keys the layout consumes via `layout::weather_now`).
#[derive(Debug, Clone, Default)]
pub struct WxCurrent {
    pub temperature_2m: Option<f64>,
    pub apparent_temperature: Option<f64>,
    pub wind_speed_10m: Option<f64>,
    pub relative_humidity_2m: Option<f64>,
    pub weather_code: Option<i64>,
}

/// The 14-day strip inputs (`wx.daily`): date strings + parallel value arrays.
#[derive(Debug, Clone, Default)]
pub struct WxDaily {
    pub time: Vec<String>,
    pub weather_code: Vec<i64>,
    pub temperature_2m_max: Vec<f64>,
    pub temperature_2m_min: Vec<f64>,
    pub uv_index_max: Vec<f64>,
}

/// `GET /api/weather` — the server's cached payload (server adds a `cache` marker we keep raw).
#[derive(Debug, Clone, Default)]
pub struct Weather {
    pub weather_local_day: String,
    pub current: Option<WxCurrent>,
    pub daily: WxDaily,
    pub raw: Value,
}

impl Weather {
    pub fn from_value(v: &Value) -> Self {
        let cur = v.get("current").filter(|c| c.is_object()).map(|c| WxCurrent {
            temperature_2m: get_opt_f64(c, "temperature_2m"),
            apparent_temperature: get_opt_f64(c, "apparent_temperature"),
            wind_speed_10m: get_opt_f64(c, "wind_speed_10m"),
            relative_humidity_2m: get_opt_f64(c, "relative_humidity_2m"),
            weather_code: c.get("weather_code").and_then(Value::as_i64).or_else(|| get_opt_f64(c, "weather_code").map(|f| f as i64)),
        });
        let daily = v.get("daily").cloned().unwrap_or(Value::Null);
        Self {
            weather_local_day: get_str(v, "_weatherLocalDay", ""),
            current: cur,
            daily: WxDaily {
                time: str_array(&daily, "time"),
                weather_code: i64_array(&daily, "weather_code"),
                temperature_2m_max: f64_array(&daily, "temperature_2m_max"),
                temperature_2m_min: f64_array(&daily, "temperature_2m_min"),
                uv_index_max: f64_array(&daily, "uv_index_max"),
            },
            raw: v.clone(),
        }
    }
}

/// `GET /api/weather/aqi` — the pill reads only `current.us_aqi` (app/ui/js/weather.js:36).
#[derive(Debug, Clone, Default)]
pub struct Aqi {
    pub us_aqi: Option<f64>,
    pub raw: Value,
}

impl Aqi {
    pub fn from_value(v: &Value) -> Self {
        Self { us_aqi: v.get("current").and_then(|c| c.get("us_aqi")).and_then(Value::as_f64), raw: v.clone() }
    }
}

/// One `calendars/calendars.json` manifest entry (app/ui/js/data-sources.js:35-42).
#[derive(Debug, Clone, Default)]
pub struct CalendarEntry {
    pub url: String,
    pub name: String,
    pub color: String,
    pub tag: String,
    pub owner: String,
}

/// One expanded event from `cache/events.cache.json` (version 11) — the shape
/// `cacheEventToRuntime` consumes (app/ui/js/event-cache.js:1-12; start/end are epoch ms).
#[derive(Debug, Clone)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub desc: String,
    pub location: String,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub all_day: bool,
    pub uid: String,
    pub app_owner: String,
    pub cal_name: String,
    pub cal_color: String,
    pub cal_owner: String,
    pub raw: Value,
}

/// `cache/events.cache.json` — the dashboard's PRIMARY calendar source (see S1 report); the
/// browser only falls back to client-side ICS parsing when this file is unusable.
#[derive(Debug, Clone, Default)]
pub struct EventsCache {
    pub version: u64,
    pub generated_at: i64,
    pub window_start: i64,
    pub window_end: i64,
    pub events: Vec<CalendarEvent>,
    pub issues: Vec<String>,
    pub raw: Value,
}

impl EventsCache {
    pub fn from_value(v: &Value) -> Self {
        let events = v
            .get("events")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        let start_ms = e.get("start").and_then(Value::as_i64)?;
                        let cal = e.get("cal").cloned().unwrap_or(Value::Null);
                        Some(CalendarEvent {
                            id: get_str(e, "id", ""),
                            title: get_str(e, "title", "(no title)"),
                            desc: get_str(e, "desc", ""),
                            location: get_str(e, "location", ""),
                            start_ms,
                            end_ms: e.get("end").and_then(Value::as_i64),
                            all_day: get_bool(e, "allDay", false),
                            uid: get_str(e, "uid", ""),
                            app_owner: get_str(e, "appOwner", ""),
                            cal_name: get_str(&cal, "name", ""),
                            cal_color: get_str(&cal, "color", ""),
                            cal_owner: get_str(&cal, "owner", ""),
                            raw: e.clone(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            version: get_u64(v, "version", 0),
            generated_at: get_i64(v, "generatedAt", 0),
            window_start: get_i64(v, "windowStart", 0),
            window_end: get_i64(v, "windowEnd", 0),
            events,
            issues: str_array(v, "issues"),
            raw: v.clone(),
        }
    }
}

/// The four message-feed files the compliment lane fetches (list in
/// app/kiosk/tools/capture/scenes_boot.js:33-34). The lane picks weighted `text` entries;
/// message-cache `items` stay raw (intents/portals arrive with later chunks).
#[derive(Debug, Clone, Default)]
pub struct Messages {
    pub compliment_texts: Vec<String>,
    pub compliment_total: f64,
    pub cache_items: Vec<Value>,
    pub cache_generated_at: i64,
    pub temp_items: Vec<Value>,
    pub scheduled_items: Vec<Value>,
    pub raw_compliments: Value,
    pub raw_message_cache: Value,
}

impl Messages {
    pub fn compliments_from_value(v: &Value) -> Self {
        let mut m = Self::default();
        m.compliment_total = get_f64(v, "total", 0.0);
        for e in value_array(v, "messages") {
            if let Some(t) = e.get("text").and_then(Value::as_str) {
                m.compliment_texts.push(t.to_string());
            }
        }
        m.raw_compliments = v.clone();
        m
    }
    pub fn message_cache_from_value(v: &Value, m: &mut Self) {
        m.cache_items = value_array(v, "items");
        m.cache_generated_at = get_i64(v, "generatedAt", 0);
        m.raw_message_cache = v.clone();
    }
}

/// `GET /api/family-board/summary` — the footer reads `urgentCount`/`message`/`note`/`alert`.
#[derive(Debug, Clone, Default)]
pub struct FamilyBoard {
    pub urgent_count: Option<f64>,
    pub raw: Value,
}

impl FamilyBoard {
    pub fn from_value(v: &Value) -> Self {
        Self { urgent_count: get_opt_f64(v, "urgentCount"), raw: v.clone() }
    }
}

// T6-C7: `TodoDock` lives in `data::todo` now (this file is at the 400-line cap); the
// re-export keeps every `use super::model::TodoDock` compiling unchanged.
pub use super::todo::TodoDock;

/// `GET /api/health` — the stale/warning banner reads `warnings[].{key,level,message}`.
#[derive(Debug, Clone, Default)]
pub struct Health {
    pub warnings: Vec<HealthWarning>,
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct HealthWarning {
    pub key: String,
    pub level: String,
    pub message: String,
}

impl Health {
    pub fn from_value(v: &Value) -> Self {
        let warnings = value_array(v, "warnings")
            .into_iter()
            .map(|w| HealthWarning { key: get_str(&w, "key", ""), level: get_str(&w, "level", ""), message: get_str(&w, "message", "") })
            .collect();
        Self { warnings, raw: v.clone() }
    }
}
