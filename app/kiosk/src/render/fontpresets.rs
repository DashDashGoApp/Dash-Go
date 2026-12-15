// FontPreset table + area resolver: a faithful port of FONT_PRESETS / applyDashboardTypographySettings
// from app/ui/js/settings-runtime.js (1.5.26, release ca1f051). The stack strings below are copied
// character-for-character from settings-runtime.js:26-30 — keep them in sync if the web UI changes.
// "When downloaded" presets (rounded → Nunito, readable → Atkinson Hyperlegible) need no special case:
// the stack lists the downloadable family first and fontreg skips families that are not installed, so a
// missing download falls through to the next entry exactly like the web path (matrix §1 preset table).

/// (preset key, sans stack, mono stack) — settings-runtime.js:26-30.
pub const FONT_PRESETS: [(&str, &str, &str); 5] = [
    // :26
    ("default",
     "'Libre Franklin','Libre Franklin Fallback',system-ui,'Noto Sans','DejaVu Sans',sans-serif",
     "'DM Mono','DM Mono Fallback','DejaVu Sans Mono',ui-monospace,monospace"),
    // :27
    ("system",
     "system-ui,'Noto Sans','DejaVu Sans',sans-serif",
     "ui-monospace,'Noto Sans Mono','DejaVu Sans Mono',monospace"),
    // :28 (rounded: mono stack is the same string as sans)
    ("rounded",
     "'Nunito','Libre Franklin','Libre Franklin Fallback',system-ui,sans-serif",
     "'Nunito','Libre Franklin','Libre Franklin Fallback',system-ui,sans-serif"),
    // :29 (readable: mono stack is the same string as sans)
    ("readable",
     "'Atkinson Hyperlegible','DejaVu Sans',system-ui,sans-serif",
     "'Atkinson Hyperlegible','DejaVu Sans',system-ui,sans-serif"),
    // :30 (mono: sans stack is the same string as mono)
    ("mono",
     "'DM Mono','DM Mono Fallback','DejaVu Sans Mono',ui-monospace,monospace",
     "'DM Mono','DM Mono Fallback','DejaVu Sans Mono',ui-monospace,monospace"),
];

/// FONT_PRESETS[key] with the JS fallback of `default` for unknown keys (`(FONT_PRESETS[x]||FONT_PRESETS.default)`).
pub fn preset_stacks(key: &str) -> (&'static str, &'static str) {
    FONT_PRESETS.iter().find(|(k, _, _)| *k == key).map(|(_, s, m)| (*s, *m)).unwrap_or((FONT_PRESETS[0].1, FONT_PRESETS[0].2))
}

/// The dashboard text areas whose font can be overridden per area (settings-runtime.js:14-17, applied
/// :108-158). `WeatherDisplay` is the weather display block (--dash-weather-display-font, :142);
/// `Weather` is the weather meta/detail block (--dash-weather-font, :141).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Area { Calendar, Clock, Weather, WeatherDisplay, Message }

/// Which stack an area paints: calendar/weather/messages always use the preset's **sans** stack
/// (:112, :141, :155); clock (:104-106, :122) and the weather display (:142) use the **mono** stack
/// when the effective preset is `default` or `mono`, otherwise the sans stack.
/// `per_area` = the area's *explicit* user choice (calendarTextFont/clockTextFont/weatherTextFont/
/// messageTextFont, dashboardTypographyEffectiveFont :85-88); `None` = never explicitly chosen → the
/// global `fontPreset` applies. Unknown preset keys fall back to `default` like the JS does.
pub fn area_stack(area: Area, per_area: Option<&str>, font_preset: &str) -> &'static str {
    let key = per_area.unwrap_or(font_preset);
    let (sans, mono) = preset_stacks(key);
    let mono_slot = matches!(area, Area::Clock | Area::WeatherDisplay) && (key == "default" || key == "mono");
    if mono_slot { mono } else { sans }
}

/// The font settings that resolve the dashboard area stacks — the settings.json keys
/// `applyDashboardTypographySettings` reads (settings-runtime.js:108-158). `font_preset` is the
/// global `fontPreset`; each per-area field is the user's EXPLICIT pick
/// (calendarTextFont/clockTextFont/weatherTextFont/messageTextFont tracked by
/// DASHBOARD_TYPOGRAPHY_EXPLICIT_FONT_KEYS, :73-84) — `None` = never explicitly picked, so the
/// global preset applies (`dashboardTypographyEffectiveFont` :85-88).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FontSettings {
    pub font_preset: String,
    pub calendar_text_font: Option<String>,
    pub clock_text_font: Option<String>,
    pub weather_text_font: Option<String>,
    pub message_text_font: Option<String>,
}

/// The stack strings the five dashboard font slots get under a `FontSettings` — the CSS custom
/// properties `applyDashboardTypographySettings` writes: `--dash-calendar-event-font` (:112),
/// `--dash-clock-font` (:122), `--dash-weather-font` (:141), `--dash-weather-display-font` (:142)
/// and `--dash-message-font` (:155). Four settings areas; weather carries two slots (the display
/// block and the meta block) exactly like the JS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaStacks {
    pub calendar: &'static str,
    pub clock: &'static str,
    pub weather: &'static str,
    pub weather_display: &'static str,
    pub message: &'static str,
}

impl FontSettings {
    /// Resolve every area slot, mirroring `applyDashboardTypographySettings` slot for slot —
    /// including the raw-key mono quirk (tests/fontreg.rs:187-189): the mono-slot test is
    /// `["default","mono"].includes(effectiveFont)` on the RAW key, so an unknown preset key gets
    /// the `default` preset's stacks but through the SANS slot, not the mono one (`area_stack`
    /// encodes the same rule; the strings here come from `preset_stacks`' JS fallback).
    pub fn area_stacks(&self) -> AreaStacks {
        let g = self.font_preset.as_str();
        // per-area None => area_stack falls through to the global preset (its own contract)
        let a = |area: Area, per: &Option<String>| area_stack(area, per.as_deref(), g);
        AreaStacks {
            calendar: a(Area::Calendar, &self.calendar_text_font),
            clock: a(Area::Clock, &self.clock_text_font),
            weather: a(Area::Weather, &self.weather_text_font),
            weather_display: a(Area::WeatherDisplay, &self.weather_text_font),
            message: a(Area::Message, &self.message_text_font),
        }
    }
}

/// The (old stack -> new stack) pairs a settings change implies, deduplicated and in slot order
/// (calendar, clock, weather, weather-display, message), skipping slots that do not change. Feeds
/// the kiosk seed rewrite `Scene::with_stacks` (T3 replaces it by rebuilding scene text items).
pub fn stack_changes(old: &FontSettings, new: &FontSettings) -> Vec<(&'static str, &'static str)> {
    let (a, b) = (old.area_stacks(), new.area_stacks());
    let slots = [(a.calendar, b.calendar), (a.clock, b.clock), (a.weather, b.weather), (a.weather_display, b.weather_display), (a.message, b.message)];
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    for (o, n) in slots {
        if o != n && !out.contains(&(o, n)) { out.push((o, n)); }
    }
    out
}
