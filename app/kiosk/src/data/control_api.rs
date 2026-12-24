//! F22a — the Dashboard Control console's DATA layer: the Overview page's reads, the PIN gate's
//! lock-status read, and the exact write routes the Overview quick actions use.
//!
//! 1.5.26 source of truth (`app/ui/js/` at tag v1.5.26):
//! * one header: `api()` sets `X-Dashboard-Token: CTRL_TOKEN` on every request when the token is
//!   non-empty (`control-api.js:62`), GETs included — hence [`AuthClient::get_json_auth`].
//! * a `401 {"error":"locked"}` clears the token and shows the pad (`control-api.js:18`); it is a
//!   STATE, not an error, and every read below maps it to [`AuthError::Locked`].
//! * `GET /api/status` → `cachedApi("/api/status", renderCtrlStatus)` (`control-navigation.js:329`).
//! * `GET /api/doctor/status` → `renderCtrlHealthOverview` (`control-status-health.js:138`).
//! * `GET /api/lock/status` → `controlLockStatus()` (`control-location-lock.js:82`): a plain
//!   `fetch(..., {cache:"no-store"})` with the same header, outside the GET cache; a FAILED read
//!   becomes `{enabled:false}` (`:88`).
//! * `POST /api/doctor {"fix":false,"plan":false}` → `runFullHealthCheck(false …)`
//!   (`control-status-health.js:118`, body at `:126`).
//! * `POST /api/calendars/sync {}` and `POST /api/browser/restart {}` — the two Overview quick
//!   actions that WRITE (`control-system-actions.js:105,121`). "Screen off" is local
//!   (`requestDisplaySleep`) and "Refresh data" re-runs the dashboard's own GETs.
//!
//! Nothing here invents a value: every string is the one `renderCtrlStatus` would paint, or the
//! em dash it paints when the payload has nothing (`"—"`).
use serde_json::Value;

use super::auth::{AuthClient, AuthError};

/// `GET /api/status` (`control-navigation.js:329`).
pub const STATUS_PATH: &str = "/api/status";
/// `GET /api/doctor/status` (`control-status-health.js:138`).
pub const DOCTOR_STATUS_PATH: &str = "/api/doctor/status";
/// `POST /api/doctor` (`control-status-health.js:126`).
pub const DOCTOR_PATH: &str = "/api/doctor";
/// `GET /api/lock/status` (`control-location-lock.js:82`).
pub const LOCK_STATUS_PATH: &str = "/api/lock/status";
/// `POST /api/lock/revoke` (`control-lifecycle.js:88`).
pub const REVOKE_PATH: &str = "/api/lock/revoke";
/// `POST /api/calendars/sync` (`control-system-actions.js:105`).
pub const CALENDARS_SYNC_PATH: &str = "/api/calendars/sync";
/// `POST /api/browser/restart` (`control-system-actions.js:121`).
pub const BROWSER_RESTART_PATH: &str = "/api/browser/restart";

/// The PIN gate's view of `/api/lock/status`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockStatus {
    pub enabled: bool,
    /// `available:false` = the PIN configuration could not be read; the pad disables its keys and
    /// shows `error` (`control-location-lock.js:337`).
    pub available: bool,
    /// The server's own message for an unusable configuration.
    pub error: String,
    pub timeout: String,
    pub timeout_label: String,
    /// `lockoutRemaining` seconds still to serve before the pad accepts digits (`:340`).
    pub lockout_remaining: u32,
    /// `options[]` — `{value,label,seconds}`; `seconds` is null for "until reboot".
    pub options: Vec<LockOption>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockOption {
    pub value: String,
    pub label: String,
    pub seconds: Option<i64>,
}

impl LockStatus {
    pub fn from_value(v: &Value) -> LockStatus {
        let secs = |o: &Value| o.get("seconds").and_then(Value::as_i64);
        LockStatus {
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            // `available` absent means "assume usable": only an explicit false blocks the pad.
            available: v.get("available").and_then(Value::as_bool).unwrap_or(true),
            error: s(v, "error"),
            timeout: s(v, "timeout"),
            timeout_label: s(v, "timeoutLabel"),
            lockout_remaining: v.get("lockoutRemaining").and_then(Value::as_u64).unwrap_or(0) as u32,
            options: v
                .get("options")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|o| LockOption { value: s(o, "value"), label: s(o, "label"), seconds: secs(o) }).collect())
                .unwrap_or_default(),
        }
    }
}

/// One `ctrlStat`: the label row and the value row (`control-status-health.js:3-12`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub label: String,
    pub value: String,
}

/// The Overview "Device status" card, grouped exactly as `renderCtrlStatus` groups it
/// (`control-status-health.js:24-58`): Network, Device, Data freshness, plus the collapsed
/// "More device details" disclosure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusModel {
    pub network: Vec<Stat>,
    pub device: Vec<Stat>,
    pub freshness: Vec<Stat>,
    pub more: Vec<Stat>,
    pub gauges: Gauges,
}

/// The numbers behind the Overview's gauges. `None` = the server did not say (an older server has no
/// totals), which draws the value without a bar. Temperature is in tenths of a degree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gauges {
    pub signal: Option<i64>,
    pub temp_dc: Option<i64>,
    pub mem_free_mb: Option<i64>,
    pub mem_total_mb: Option<i64>,
    pub disk_free_mb: Option<i64>,
    pub disk_total_mb: Option<i64>,
}

/// What the dashboard itself knows about freshness (`lastCalOK`, `lastWxOK`, `EVENTS.length`).
/// The live loop supplies these; the model never invents a timestamp.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fresh {
    pub cal_ok_ms: Option<i64>,
    pub wx_ok_ms: Option<i64>,
    pub events: usize,
    /// `BOOT_TS` — the page's own start, for the "Page running" row.
    pub boot_ms: Option<i64>,
}

impl StatusModel {
    /// `renderCtrlStatus(st)` (`control-status-health.js:24`).
    pub fn from_value(st: &Value, fresh: &Fresh, now_ms: i64) -> StatusModel {
        let wifi = st.get("wifi").cloned().unwrap_or(Value::Null);
        let map = st.get("map").cloned().unwrap_or(Value::Null);
        let prov = map.get("provider").cloned().unwrap_or(Value::Null);
        let network = vec![
            stat("WiFi", non_empty(s(&wifi, "ssid")).unwrap_or_else(|| "not connected".into())),
            stat("Signal", wifi.get("signal").and_then(Value::as_i64).map(|v| format!("{v}%")).unwrap_or_else(dash)),
            stat("IP address", s(&wifi, "ip")),
        ];
        let profile = if !s(st, "profileLabel").is_empty() { s(st, "profileLabel") } else { profile_label(&s(st, "profile")) };
        let device = vec![
            stat("Performance profile", profile),
            stat("CPU temp", st.get("temp_c").and_then(Value::as_f64).map(|v| format!("{v:.1}\u{00b0}C")).unwrap_or_else(dash)),
            stat("Available RAM", st.get("mem_avail_mb").and_then(Value::as_i64).map(|v| format!("{v} MB")).unwrap_or_else(dash)),
            stat("Disk free", disk_free(st)),
        ];
        let freshness = freshness_rows(fresh, now_ms);
        let prewarm = if map.get("prewarm").and_then(|p| p.get("running")).and_then(Value::as_bool) == Some(true) {
            "running".to_string()
        } else {
            match map.get("prewarm").and_then(|p| p.get("lastEnd")).and_then(Value::as_i64) {
                // `map.prewarm.lastEnd` is a SECONDS stamp (`control-status-health.js:59`).
                Some(secs) => age_label(Some(secs), now_ms),
                None => "not yet".into(),
            }
        };
        let more = vec![
            stat("Hostname", s(st, "hostname")),
            stat("CPU freq", st.get("freq_mhz").and_then(Value::as_i64).map(|v| format!("{v} MHz")).unwrap_or_else(dash)),
            stat("CPU load", scalar(st.get("load"))),
            stat("Swap used", st.get("swap_used_mb").and_then(Value::as_i64).map(|v| format!("{v} MB")).unwrap_or_else(dash)),
            stat("Throttling", match st.get("throttled") {
                None | Some(Value::Null) => dash(),
                Some(Value::String(t)) if t == "0x0" => "none".into(),
                Some(v) => scalar(Some(v)),
            }),
            stat("Uptime", s(st, "uptime")),
            stat("Map provider", match non_empty(s(&prov, "primaryLabel")) {
                Some(l) => l,
                None => non_empty(s(&prov, "primary")).unwrap_or_else(|| "auto".into()),
            }),
            stat(
                "Map images",
                format!(
                    "{} files \u{00b7} {} locations",
                    map.get("imageCount").map(|v| scalar(Some(v))).unwrap_or_else(dash),
                    map.get("imageLocationCount").map(|v| scalar(Some(v))).unwrap_or_else(dash)
                ),
            ),
            stat("Map prewarm", prewarm),
            stat("Display fonts", if st.get("fontsPresent").and_then(Value::as_bool) == Some(false) { "missing \u{00b7} using fallbacks".into() } else { "present".into() }),
            // `fmtAge(now - BOOT_TS)`; with no boot stamp the row is the em dash, never a fake age.
            stat("Page running", age_label(fresh.boot_ms, now_ms)),
        ];
        let n = |k: &str| st.get(k).and_then(Value::as_i64);
        let gauges = Gauges {
            signal: wifi.get("signal").and_then(Value::as_i64),
            temp_dc: st.get("temp_c").and_then(Value::as_f64).map(|t| (t * 10.0).round() as i64),
            mem_free_mb: n("mem_avail_mb"),
            mem_total_mb: n("mem_total_mb").filter(|v| *v > 0),
            disk_free_mb: n("disk_free_mb"),
            disk_total_mb: n("disk_total_mb").filter(|v| *v > 0),
        };
        StatusModel { network, device, freshness, more, gauges }
    }
}

/// The most doctor issues the model keeps: the two cards that show them slice 4 and 5, so a small
/// bound above both keeps the RAM cap without deciding for either consumer.
pub const ISSUE_KEEP: usize = 8;

/// The Overview "Health check" card (`renderCtrlHealthOverview`, `control-status-health.js:133`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DoctorModel {
    pub exists: bool,
    pub label: String,
    /// `checkedAt * 1000`; the caller formats it (the card carries it right-aligned).
    pub checked_at: Option<i64>,
    pub fix_count: i64,
    pub fail_count: i64,
    pub warn_count: i64,
    /// The doctor's issues, `(section, message, level)`. The model keeps up to [`ISSUE_KEEP`] and
    /// each CARD slices its own count: `renderCtrlHealthOverview` takes 4
    /// (`control-status-health.js:148`, the Overview health card) and `renderDoctorSummaryCard`
    /// takes 5 (`:103`, the System Diagnostics card). The cap is per consumer — the shared model
    /// must not choose one of them.
    pub issues: Vec<(String, String, String)>,
}

impl DoctorModel {
    pub fn from_value(d: &Value) -> DoctorModel {
        let exists = d.get("exists").and_then(Value::as_bool).unwrap_or(false);
        let issues = d
            .get("issues")
            .and_then(Value::as_array)
            .map(|a| a.iter().take(ISSUE_KEEP).map(|i| (s(i, "section"), s(i, "message"), s(i, "level"))).collect())
            .unwrap_or_default();
        DoctorModel {
            exists,
            label: s(d, "label"),
            checked_at: d.get("checkedAt").and_then(Value::as_i64).map(|t| t * 1000),
            fix_count: d.get("fixCount").and_then(Value::as_i64).unwrap_or(0),
            fail_count: d.get("failCount").and_then(Value::as_i64).unwrap_or(0),
            warn_count: d.get("warnCount").and_then(Value::as_i64).unwrap_or(0),
            issues,
        }
    }

    /// `d.exists ? "${fixed} fixed · ${fail} fail · ${warn} warn" : "No saved result yet."`
    /// (`control-status-health.js:146`).
    pub fn meta(&self) -> String {
        if self.exists {
            format!("{} fixed \u{00b7} {} fail \u{00b7} {} warn", self.fix_count, self.fail_count, self.warn_count)
        } else {
            "No saved result yet.".into()
        }
    }
}

/// `GET /api/status` through the token client.
pub fn load_status(auth: &mut AuthClient) -> Result<Value, AuthError> {
    auth.get_json_auth(STATUS_PATH)
}

/// `GET /api/doctor/status`.
pub fn load_doctor(auth: &mut AuthClient) -> Result<Value, AuthError> {
    auth.get_json_auth(DOCTOR_STATUS_PATH)
}

/// `GET /api/lock/status` — a FAILED read is `{enabled:false}` in 1.5.26 (`:84-88`), so no console
/// is ever gated by a server that is simply not answering.
pub fn load_lock(auth: &mut AuthClient) -> LockStatus {
    match auth.get_json_auth(LOCK_STATUS_PATH) {
        Ok(v) => LockStatus::from_value(&v),
        Err(_) => LockStatus::default(),
    }
}


/// `POST /api/doctor {"fix":fix,"plan":plan}` — both fields always present (`:126`).
pub fn run_doctor(auth: &mut AuthClient, fix: bool, plan: bool) -> Result<Value, AuthError> {
    auth.post_json_auth(DOCTOR_PATH, &serde_json::json!({ "fix": fix, "plan": plan }))
}

/// `POST /api/calendars/sync {}` — the body is the empty OBJECT, not "no body" (`:105`).
pub fn sync_calendars(auth: &mut AuthClient) -> Result<Value, AuthError> {
    auth.post_json_auth(CALENDARS_SYNC_PATH, &serde_json::json!({}))
}

/// `POST /api/browser/restart {}` (`:121`).
pub fn restart_browser(auth: &mut AuthClient) -> Result<Value, AuthError> {
    auth.post_json_auth(BROWSER_RESTART_PATH, &serde_json::json!({}))
}

/// `POST /api/lock/revoke {}` with the token that was just cleared (`control-lifecycle.js:86-90`).
pub fn revoke(port: u16, token: &str) {
    let _ = crate::data::http_auth::send(
        port,
        crate::data::http_auth::Method::Post,
        REVOKE_PATH,
        Some(b"{}"),
        &[(super::auth::TOKEN_HEADER, token)],
        4096,
    );
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn non_empty(v: String) -> Option<String> {
    (!v.is_empty()).then_some(v)
}

fn scalar(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => dash(),
    }
}

fn dash() -> String {
    "\u{2014}".into()
}

/// `[label, value]` — an empty value paints the em dash (`wifi.ip||"—"`, `:30`).
/// `["Calendar data",ago(lastCalOK)],["Weather data",ago(lastWxOK)],["Events loaded",String(EVENTS.length)]`
/// (`control-status-health.js:42-44`). Public so the console can refresh JUST these three rows when
/// the dashboard's loader feeds new client state (the values are the dashboard's, not the server's).
pub fn freshness_rows(fresh: &Fresh, now_ms: i64) -> Vec<Stat> {
    vec![
        stat("Calendar data", age_label(fresh.cal_ok_ms, now_ms)),
        stat("Weather data", age_label(fresh.wx_ok_ms, now_ms)),
        stat("Events loaded", fresh.events.to_string()),
    ]
}

fn stat(label: &str, value: String) -> Stat {
    Stat { label: label.into(), value: if value.is_empty() { dash() } else { value } }
}

fn disk_free(st: &Value) -> String {
    match st.get("disk_free_mb").and_then(Value::as_i64) {
        Some(mb) if mb >= 2048 => format!("{:.1} GB", mb as f64 / 1024.0),
        Some(mb) => format!("{mb} MB"),
        None => dash(),
    }
}

/// `profileLabel(name)` (`control-ui.js:219`) — the same map, same default.
fn profile_label(name: &str) -> String {
    let k = if name.is_empty() { "balanced" } else { name }.to_lowercase();
    match k.as_str() {
        "lite" | "zero2" | "low" | "low-power" => "Lite".into(),
        "balanced" => "Balanced".into(),
        "enhanced" | "maximum" => "Enhanced".into(),
        "custom" => "Custom".into(),
        other => {
            let mut c = other.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => "Balanced".into(),
            }
        }
    }
}

/// Normalise a stamp to epoch MILLISECONDS. The Go server's calendar cache stamps
/// `events.cache.json`'s `generatedAt` in SECONDS (`time.Now().Unix()`,
/// `app/internal/weather/weather_payload.go:275`, `app/internal/calendar/events/types.go:108`)
/// while the message cache stamps ms (`nowMillis`), and 1.5.26's `ago()` feeds both into a
/// `Date.now()` subtraction — the epoch mismatch that painted `Cache 20756d ago`. The JS side
/// already carries the same rule for message feeds (`normalizeEpochMs`,
/// `app/ui/js/display-health.js:21`); this is its Rust twin, applied to EVERY console age.
pub fn epoch_ms(raw: i64) -> i64 {
    if raw > 0 && raw < 100_000_000_000 { raw * 1000 } else { raw }
}

/// ONE age string for the console (FX96 item 11): `never` for an absent stamp, `just now` under a
/// minute, then `Nm ago` / `Nh ago` / `Nd ago`. The delta is normalised (seconds→ms) and FLOORED at
/// zero, so a stamp ahead of the clock reads `just now` instead of the 1.5.26 captures' `-10776m`.
pub fn age_label(ts: Option<i64>, now_ms: i64) -> String {
    match ts.map(epoch_ms) {
        Some(t) if t > 0 => {
            let age = (now_ms - t).max(0);
            if age < 60_000 { "just now".into() } else { format!("{} ago", fmt_age(age)) }
        }
        _ => "never".into(),
    }
}

/// `fmtAge(ms)` (`display-health.js:14`): minutes below an hour, then hours below 48, then days —
/// each `Math.round`ed (half toward +inf), never "just now".
pub fn fmt_age(ms: i64) -> String {
    let m = round_half_up(ms.max(0) as f64 / 60_000.0) as f64;
    if m < 60.0 {
        return format!("{}m", m as i64);
    }
    let h = round_half_up(m / 60.0) as f64;
    if h < 48.0 {
        return format!("{}h", h as i64);
    }
    format!("{}d", round_half_up(h / 24.0))
}

/// JS `Math.round` is half-toward-+inf, not Rust's half-away-from-zero.
fn round_half_up(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}
