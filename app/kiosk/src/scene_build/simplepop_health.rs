//! F6 — the FOOTER HEALTH-WARNING popups, all four variants of `openHealthWarningSilencePopup`
//! (`app/ui/js/health-warning-actions.js:58-118`).
//!
//! The entry dispatch is 1.5.26's own (`:111-118`):
//! * exactly ONE silenceable entry → the DURATION popup (`openHealthWarningDurationPopup`, `:58`);
//! * more than one → the SELECTION popup (`openHealthWarningSelectionPopup`, `:86`);
//! * none → the INFO popup (`openHealthWarningInfoPopup`, `:102`), the critical-device notice.
//! The DURATION popup paints two different variants by itself: the note is the device sentence for
//! `tier==="device"` and the "Device, storage, update…" sentence otherwise (`:54-57`), so the four
//! variants are duration/device, duration/data, selection and info.
//!
//! Every string here is quoted from that file; the writes are [`silence_body`].
use super::simplepop::{Block, Btn, BtnKind, Mode, SimplePopup, Spec};

/// `HEALTH_WARNING_SILENCE_DURATIONS` (`:6-12`), minutes + label, verbatim.
pub const DURATIONS: [(u32, &str); 5] = [(15, "15 min"), (60, "1 hour"), (240, "4 hours"), (720, "12 hours"), (1440, "24 hours")];

/// One `ACTIVE_STALE_WARNINGS` row (`display-health.js:48-54`): `{key,text,tier,silenceable,ageMs}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub key: String,
    pub text: String,
    pub tier: String,
    pub silenceable: bool,
    pub age_ms: i64,
}

impl Entry {
    pub fn device(&self) -> bool {
        self.tier == "device"
    }
}

/// The four variants the dispatch can reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    DurationDevice,
    DurationData,
    Selection,
    Info,
}

/// `openHealthWarningSilencePopup`'s three-way dispatch (`:111-118`), plus the duration popup's own
/// tier split. `None` = `if(!entries.length) return` — the pill is not actionable.
pub fn variant(entries: &[Entry]) -> Option<Variant> {
    if entries.is_empty() {
        return None;
    }
    let silenceable: Vec<&Entry> = entries.iter().filter(|e| e.silenceable).collect();
    if silenceable.len() == 1 {
        return Some(if silenceable[0].device() { Variant::DurationDevice } else { Variant::DurationData });
    }
    if silenceable.len() > 1 {
        return Some(Variant::Selection);
    }
    Some(Variant::Info)
}

/// `healthWarningKeyLabel` (`:14-17`).
pub fn key_label(key: &str) -> String {
    let label = match key {
        "messages" => "Message freshness reminder",
        "weather" => "Weather freshness reminder",
        "calendar" => "Calendar freshness reminder",
        "storage" => "Storage health notice",
        "clock" => "Clock health notice",
        "config" => "Configuration health notice",
        "update" => "Dash-Go application update notice",
        "postUpdate" => "Dash-Go post-update verification notice",
        "healthGuard" => "Health guard notice",
        _ => "Dashboard health notice",
    };
    label.to_string()
}

/// `healthWarningAgeLabel` (`:18-25`): minutes, then hours, then days, each singular-aware.
pub fn age_label(ms: i64) -> String {
    let minutes = ((ms.max(0) as f64) / 60000.0).round() as i64;
    if minutes < 60 {
        return format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" });
    }
    let hours = ((minutes as f64) / 60.0).round() as i64;
    if hours < 48 {
        return format!("{hours} hour{}", if hours == 1 { "" } else { "s" });
    }
    let days = ((hours as f64) / 24.0).round() as i64;
    format!("{days} day{}", if days == 1 { "" } else { "s" })
}

/// `healthWarningDetail` (`:26-33`).
pub fn detail(e: &Entry) -> String {
    if e.key == "messages" {
        return format!("Messages have not refreshed in {}. This reminder is shown only because one or more message feed categories are enabled.", age_label(e.age_ms));
    }
    if e.key == "weather" {
        return "Weather data may be older than expected.".into();
    }
    if e.key == "calendar" {
        return "Calendar data may be older than expected.".into();
    }
    if e.tier == "device" {
        return "This device notice can be hidden temporarily while you review it. The diagnostic remains available in Dashboard Control, and critical device failures remain visible.".into();
    }
    "This dashboard reminder can be hidden temporarily while you review it.".into()
}

/// `healthWarningSilenceNote` (`:54-57`).
pub fn silence_note(e: &Entry) -> String {
    if e.tier == "device" {
        return "This hides only this non-critical footer notice until the selected time. It does not clear diagnostics, repair status, or a later critical failure.".into();
    }
    "Device, storage, update, clock, and repair concerns remain visible.".into()
}

/// Button ids the duration popup paints: `DURATIONS[i].0` minutes, then Cancel.
pub const ACT_CANCEL: u16 = 1;
/// The selection popup's Cancel.
pub const ACT_SELECT_CANCEL: u16 = 2;
/// The info popup's Close.
pub const ACT_CLOSE: u16 = 3;

fn duration_id(minutes: u32) -> u16 {
    100 + (minutes as u16 / 15)
}

/// The minutes behind a duration button id, if it is one.
pub fn duration_of(id: u16) -> Option<u32> {
    DURATIONS.iter().find(|(m, _)| duration_id(*m) == id).map(|(m, _)| *m)
}

fn cancel() -> Btn {
    Btn::new(ACT_CANCEL, "Cancel").kind(BtnKind::Ghost)
}

/// The DURATION popup (`:58-85`), for one silenceable entry.
pub fn duration_spec(e: &Entry) -> Spec {
    let buttons = DURATIONS.iter().map(|(m, label)| Btn::new(duration_id(*m), label).kind(BtnKind::Duration)).collect();
    Spec {
        mode: Mode::Health,
        title: "Check soon".into(),
        when: key_label(&e.key),
        blocks: vec![
            Block::Text(super::simplepop::TextCls::Copy, detail(e)),
            Block::Text(super::simplepop::TextCls::Prompt, "Silence this notice for:".into()),
            Block::Buttons { cols: 2, gap: 10.0, btn_h: 48.0, buttons },
            Block::Text(super::simplepop::TextCls::Status, String::new()),
            Block::Text(super::simplepop::TextCls::Note, silence_note(e)),
            Block::Buttons { cols: 1, gap: 8.0, btn_h: 48.0, buttons: vec![cancel()] },
        ],
    }
}

/// The SELECTION popup (`:86-101`): one left-aligned choice per silenceable entry, then the
/// critical-device sentence when the list also carries a non-silenceable device notice.
pub fn selection_spec(entries: &[Entry]) -> Spec {
    let choices: Vec<Btn> = entries
        .iter()
        .filter(|e| e.silenceable)
        .enumerate()
        .map(|(i, e)| Btn::new(10 + i as u16, &e.text).kind(BtnKind::Choice))
        .collect();
    let mut blocks = vec![Block::Text(super::simplepop::TextCls::Copy, "Choose a warning to silence temporarily.".into())];
    let critical: Vec<&str> = entries.iter().filter(|e| !e.silenceable && e.device()).map(|e| e.text.as_str()).collect();
    if !critical.is_empty() {
        blocks.push(Block::Text(
            super::simplepop::TextCls::DeviceNote,
            format!("Critical device notice: {}. It remains visible.", critical.join(" · ")),
        ));
    }
    blocks.push(Block::Buttons { cols: 1, gap: 9.0, btn_h: 48.0, buttons: choices });
    blocks.push(Block::Buttons { cols: 1, gap: 8.0, btn_h: 48.0, buttons: vec![Btn::new(ACT_SELECT_CANCEL, "Cancel").kind(BtnKind::Ghost)] });
    Spec { mode: Mode::Health, title: "Check soon".into(), when: "Choose a warning".into(), blocks }
}

/// The INFO popup (`:102-110`): the critical device notices only.
pub fn info_spec(entries: &[Entry]) -> Spec {
    let mut joined = entries.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(" · ");
    if joined.is_empty() {
        joined = "This critical device notice cannot be temporarily silenced.".into();
    }
    Spec {
        mode: Mode::Health,
        title: "Check soon".into(),
        when: "Critical device health notice".into(),
        blocks: vec![
            Block::Text(super::simplepop::TextCls::Copy, joined),
            Block::Text(
                super::simplepop::TextCls::Note,
                "Critical device, storage, update, clock, and repair concerns remain visible until their underlying condition clears.".into(),
            ),
            Block::Buttons { cols: 1, gap: 8.0, btn_h: 48.0, buttons: vec![Btn::new(ACT_CLOSE, "Close").kind(BtnKind::Ghost)] },
        ],
    }
}

/// The spec the dispatch picks for `entries`.
pub fn spec_for(entries: &[Entry]) -> Option<Spec> {
    match variant(entries)? {
        Variant::DurationDevice | Variant::DurationData => {
            let e = entries.iter().find(|e| e.silenceable)?;
            Some(duration_spec(e))
        }
        Variant::Selection => Some(selection_spec(entries)),
        Variant::Info => Some(info_spec(entries)),
    }
}

/// `postHealthWarningSilence`'s body (`:40-48`): `{key,minutes}`, no token.
pub fn silence_body(key: &str, minutes: u32) -> serde_json::Value {
    serde_json::json!({"key": key, "minutes": minutes})
}

/// The silence route (`:43`).
pub const SILENCE_PATH: &str = "/api/health/warnings/silence";

/// Build one variant for `entries`.
pub fn build(entries: &[Entry], table: &crate::visual::styles::StyleTable, base: &crate::render::Scene, rp: &mut crate::render::Replay) -> Option<SimplePopup> {
    let spec = spec_for(entries)?;
    Some(super::simplepop::build(&spec, table, base, rp))
}
