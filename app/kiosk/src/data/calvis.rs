//! F22k — `GET /api/calendars` for the Quick-visibility popup (`ctrlCalendarVisibilityPopupRows`,
//! `control-calendars.js:281-298`) and `ctrlCalendarChip`'s colour rule (`:65-107`).
//!
//! The popup re-reads the SAME document the dashboard's own loader reads (`ctrlCalendarRefresh`
//! does `delete CTRL_CACHE["/api/calendars"]` then `discoverCalendars();loadCalendars()`,
//! `:108-118`), so a chip toggle leaves the page's own list stale until the next read: the JS
//! fetches the list AGAIN after each write and rebuilds the rows from the answer.
use serde_json::Value;

use super::calendars_api::{get_json, CALENDARS_PATH};

/// One calendar as the popup shows it: its chip label, the `{name,url}` toggle body and whether the
/// chip is ON. `ctrlCalendarEnabled` is `c.enabled!==false` — a row with no `enabled` key is SHOWN
/// (`control-calendars.js:92`).
#[derive(Clone, Debug, PartialEq)]
pub struct Cal {
    pub name: String,
    pub url: String,
    pub enabled: bool,
    /// `ctrlCalendarChipColor`'s answer: a `#hex`/`rgb()` verbatim, else the named table's value,
    /// else the default `#7fd6a8` (`:65-77`).
    pub color: String,
}

impl Cal {
    /// The `--cal-rgb` triple the chip's border/background use (`ctrlCalendarChipRgb`, `:79-90`).
    pub fn rgb(&self) -> String {
        rgba_triple(&self.color)
    }

    /// `ctrlCalendarEnabled(calendar)?"Shown":"Hidden"` (`:295`), uppercased by
    /// `.calendar-visibility-popup-state{text-transform:uppercase}` (`calendar-manager-visibility.css:15`).
    pub fn state_label(&self) -> &'static str {
        if self.enabled { "SHOWN" } else { "HIDDEN" }
    }
}

/// The popup's list model, in document order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CalVis {
    pub rows: Vec<Cal>,
}

impl CalVis {
    /// The array answer, or the wrapped `{calendars:[…]}` form; anything else is EMPTY, which is
    /// `!cals.length`'s "No active calendars" card (`:284`).
    pub fn from_value(v: &Value) -> CalVis {
        let list = v
            .as_array()
            .cloned()
            .or_else(|| v.get("calendars").and_then(|c| c.as_array()).cloned())
            .unwrap_or_default();
        let rows = list.iter().filter_map(|c| {
            let name = c.get("name")?.as_str()?;
            Some(Cal {
                name: name.to_string(),
                url: c.get("url").and_then(|u| u.as_str()).unwrap_or("").to_string(),
                enabled: c.get("enabled").and_then(|e| e.as_bool()).unwrap_or(true),
                color: chip_color(c.get("color").and_then(|x| x.as_str()).unwrap_or(name)),
            })
        }).collect();
        CalVis { rows }
    }

    /// The index of the calendar whose toggle the tag names (`cal:toggle:<url>` is the page's own
    /// spelling; the popup's chips are indexed).
    pub fn index_of(&self, url: &str) -> Option<usize> {
        self.rows.iter().position(|c| c.url == url)
    }

    /// Every calendar whose visibility is NOT `enabled` — `ctrlCalendarSetAllVisibility`'s
    /// `filter(calendar=>ctrlCalendarEnabled(calendar)!==enabled)` (`:301`).
    pub fn need_toggle(&self, enabled: bool) -> Vec<Cal> {
        self.rows.iter().filter(|c| c.enabled != enabled).cloned().collect()
    }
}

/// `ctrlCalendarChipColor` (`control-calendars.js:65-77`).
pub fn chip_color(raw: &str) -> String {
    let s = raw.trim();
    let lower = s.to_ascii_lowercase();
    if (lower.starts_with('#') && (lower.len() == 4 || lower.len() == 7)) && lower[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return lower;
    }
    if let Some(t) = rgba_triple_body(&lower) {
        return format!("rgb({t})");
    }
    let named = match lower.as_str() {
        "red" => "#e35d4f", "orange" => "#df8a1f", "yellow" | "gold" => "#ddb13d",
        "green" | "work" => "#76b82a", "teal" | "family" => "#30b59f", "cyan" => "#3fb7d6",
        "blue" | "personal" => "#4aa3f3", "purple" | "violet" => "#9b7aff",
        "pink" | "holiday" | "holidays" => "#d75f8f", "grey" | "gray" | "dst" => "#8d969d",
        "trash" => "#7f7774", "moon" => "#d99520", "seasons" => "#2fb596",
        _ => "#7fd6a8",
    };
    named.to_string()
}

/// `(\d+)\s*,\s*(\d+)\s*,\s*(\d+)` off an `rgb()`/`rgba()` string.
fn rgba_triple_body(s: &str) -> Option<String> {
    let rest = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?;
    let mut out = Vec::new();
    for part in rest.split(',') {
        if out.len() == 3 {
            break;
        }
        out.push(part.trim().parse::<u16>().ok()?);
    }
    (out.len() == 3).then(|| format!("{},{},{}", out[0], out[1], out[2]))
}

/// `ctrlCalendarChipRgb` (`:79-90`): a `#rgb`/`#rrggbb` triple, an `rgb()` triple, or the default.
pub fn rgba_triple(color: &str) -> String {
    let c = color.trim().to_ascii_lowercase();
    if c.len() == 4 && c.starts_with('#') {
        // `#abc` → `#aabbcc` (`ctrlCalendarChipRgb`, `:80-84`).
        let mut hex = String::new();
        for ch in c[1..].chars() {
            hex.push(ch);
            hex.push(ch);
        }
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&hex[0..2], 16),
            u8::from_str_radix(&hex[2..4], 16),
            u8::from_str_radix(&hex[4..6], 16),
        ) {
            return format!("{r}, {g}, {b}");
        }
    }
    if c.len() == 7 && c.starts_with('#')
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&c[1..3], 16),
            u8::from_str_radix(&c[3..5], 16),
            u8::from_str_radix(&c[5..7], 16),
        ) {
            return format!("{r}, {g}, {b}");
        }
    rgba_triple_body(&c).map(|t| t.replace(',', ", ")).unwrap_or_else(|| "127, 214, 168".into())
}

/// `api("/api/calendars")` (`:289`, `:322`): the popup's own read, one per open / per write.
pub fn load(port: u16, token: Option<&str>) -> Result<CalVis, String> {
    get_json(port, token, CALENDARS_PATH).map(|v| CalVis::from_value(&v))
}
