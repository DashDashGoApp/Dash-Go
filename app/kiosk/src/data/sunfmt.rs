//! `#sun > .suntimes > #sunrise/#sunset` — the two time runs 1.5.26 fills after every weather
//! render (`weather-now.js:91-105`, called from `weather.js:60`).
//!
//! Source of truth (frozen 1.5.26):
//! * `WX.daily.sunrise[0]` / `WX.daily.sunset[0]` — the open-meteo daily arrays the server caches
//!   (`weather-blend.js:15`, medians at `:274`). Index 0 is TODAY, never the strip's pinned index.
//! * Text: `"↑ " + FMT.hm2.format(new Date(WX.daily.sunrise[0]))` and `"↓ " + …sunset…`.
//!   `FMT.hm2` is `Intl.DateTimeFormat(LOCALE,{hour:"2-digit",minute:"2-digit",hour12:h12})`
//!   with `h12 = !CONFIG.clock24` (`data-core.js:80,91`), LOCALE `en-US` — so 24 h is `07:12`
//!   (leading zero) and 12 h is `7:12 AM` (no leading zero, U+0020 before the marker).
//! * No daily array (or an empty one): `"↑ —"` / `"↓ —"` (U+2014) — the `renderSun` fallback.
//! * The BOOT markup, before any weather load, is `–` (U+2013) in both spans (`app/index.html:51`).
//! * An open-meteo sunrise string has NO offset (`2026-11-26T07:12`), so `new Date()` parses it as
//!   LOCAL wall time; an epoch-ms value is formatted through the dashboard zone. Both land here.

use crate::time::tz::Zone;

/// The two runs plus whether they carry real times (vs a dash placeholder).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SunTimes {
    pub rise: String,
    pub set: String,
    pub have_data: bool,
}

/// The dashes, byte-exact: `—` (em dash) once `renderSun` has run without data, `–` (en dash) in
/// the untouched boot markup.
pub const NO_DATA: char = '\u{2014}';
pub const BOOT: char = '\u{2013}';

/// `FMT.hm2` for a local wall-clock `(hour, minute)`.
pub fn hm2(hour: u32, min: u32, clock24: bool) -> String {
    if clock24 {
        format!("{hour:02}:{min:02}")
    } else {
        let (h12, ap) = match hour % 24 {
            0 => (12, "AM"),
            1..=11 => (hour % 24, "AM"),
            12 => (12, "PM"),
            h => (h - 12, "PM"),
        };
        format!("{h12}:{min:02} {ap}")
    }
}

/// One daily entry (`"YYYY-MM-DDTHH:MM"` local, or epoch ms) as `(hour, minute)` in the
/// dashboard's zone. `None` for anything unparseable — `isFinite(ageH)`-style rejection.
fn parts(v: Option<&serde_json::Value>, z: &Zone) -> Option<(u32, u32)> {
    match v? {
        serde_json::Value::String(s) => {
            // Local ISO wall time: the date half may be absent in some servers' payloads.
            let t = s.rsplit_once('T').map(|(_, t)| t).unwrap_or(s.as_str());
            let mut it = t.split(':');
            let h: u32 = it.next()?.parse().ok()?;
            let m: u32 = it.next()?.get(0..2)?.parse().ok()?;
            if h < 24 && m < 60 { Some((h, m)) } else { None }
        }
        serde_json::Value::Number(n) => {
            let ms = n.as_i64()?;
            let lt = z.local(ms);
            Some((lt.hour, lt.min))
        }
        _ => None,
    }
}

/// `renderSun()` for one payload. `boot` is the pre-load markup state (`–`), used only when the
/// payload carries no weather object at all.
pub fn from_daily(wx: &serde_json::Value, clock24: bool, z: &Zone, boot: bool) -> SunTimes {
    let d = wx.get("daily");
    let rise = parts(d.and_then(|d| d.get("sunrise")).and_then(|a| a.get(0)), z);
    let set = parts(d.and_then(|d| d.get("sunset")).and_then(|a| a.get(0)), z);
    if boot {
        return SunTimes { rise: BOOT.to_string(), set: BOOT.to_string(), have_data: false };
    }
    if rise.is_none() && set.is_none() {
        return SunTimes { rise: format!("\u{2191} {NO_DATA}"), set: format!("\u{2193} {NO_DATA}"), have_data: false };
    }
    let rise = match rise {
        Some((h, m)) => format!("\u{2191} {}", hm2(h, m, clock24)),
        None => format!("\u{2191} {NO_DATA}"),
    };
    let set = match set {
        Some((h, m)) => format!("\u{2193} {}", hm2(h, m, clock24)),
        None => format!("\u{2193} {NO_DATA}"),
    };
    SunTimes { rise, set, have_data: true }
}
