//! Event identity inside the built scene's owner keys — the seam a tap resolves to an EVENT by
//! `uid`, never by slot or row order.
//!
//! 1.5.26 hands the EVENT OBJECT to every event popup: an agenda row is `[data-agenda-evid]` ->
//! `list._agendaEvents[Number(evid)]` -> `showEventPopup(ev)` (`calendar-agenda.js:9-15`); a chip
//! and an all-day bar are `showEventPopup(ev)` straight off the element that carries the event
//! (`calendar-grid-rows.js:120`, `:64`). `div.more` (`+N more`) has NO handler at all: it bubbles
//! to the day cell's `showDayPopup(day, evs)` (`calendar-grid-rows.js:132`).
//!
//! The native scene paints no DOM, so the element's data attribute becomes a MARK on the element's
//! owner-key segment: `div.ev[0]~e1f2…`, the suffix being the event `uid` hex-encoded (hex keeps
//! `>`, `~` and `[` — the key grammar's own characters — out of the key). The tap seam reads it
//! back (`kiosk::evtap`) and looks the cache row up by `uid`.
//!
//! The mark is appended AFTER the element's `[index]`, so every existing key reader keeps working:
//! `div.ev[0]~e…` still starts with `div.ev[`, and `element_key`'s `~t<digits>` rule never sees it.
//! It only ever lands in an item's `owner`; the paint-style lookup is always given the CLEAN key,
//! so no element's style can move because a uid was attached.
use serde_json::Value;

use crate::layout::calendar::cal_dates;
use crate::layout::calendar::PlanConfig;
use crate::time::tz::Zone;

/// The mark introducing the element's event uid: `div.agev[1]~e<hex>`.
pub const MARK: &str = "~e";

/// `key` with `uid` marked into its last segment; `key` itself when there is no uid (an event the
/// feed cannot name, e.g. a synthetic birthday — the tap is then inert, exactly like a `div.more`).
pub fn mark(key: &str, uid: Option<&str>) -> String {
    match uid.filter(|u| !u.is_empty()) {
        Some(u) => {
            let mut s = String::with_capacity(key.len() + MARK.len() + 2 * u.len());
            s.push_str(key);
            s.push_str(MARK);
            for b in u.bytes() {
                s.push(char::from_digit((b >> 4) as u32, 16).unwrap_or('0'));
                s.push(char::from_digit((b & 0xf) as u32, 16).unwrap_or('0'));
            }
            s
        }
        None => key.to_string(),
    }
}

/// The mark introducing an APP-CALENDAR GROUP's owner (`chores`): `div.ev.appcalgroup[3]~gchore-wheel`.
/// `showAppCalendarGroupPopup(day,rowData)` routes on `rowData.owner` (`calendar-grid-rows.js:108`),
/// and the painted title is clamped, so the owner rides the key the same way a uid does.
pub const GROUP_MARK: &str = "~g";

/// `owner` without its trailing identity mark(s) — the key's PAINT identity. Item hashes fold this
/// (a mark paints nothing, so attaching an event uid or a group owner must not move a scene's pixel
/// identity). The FIRST mark wins, so `…~gchore-wheel~e<hex>` folds to the clean element key.
pub fn unmark(owner: &str) -> std::borrow::Cow<'_, str> {
    let cut = [MARK, GROUP_MARK].iter().filter_map(|m| owner.rfind(m)).min();
    match cut {
        Some(i) if i > 0 => std::borrow::Cow::Borrowed(&owner[..i]),
        _ => std::borrow::Cow::Borrowed(owner),
    }
}

/// The app-calendar owner (`chore-wheel`) an owner key carries, if it belongs to a group chip —
/// read off whichever segment holds the mark (a run under the chip inherits it by prefix).
pub fn group_of(owner: &str) -> Option<String> {
    for seg in owner.split('>') {
        let Some(i) = seg.find(GROUP_MARK) else { continue };
        let rest = &seg[i + GROUP_MARK.len()..];
        let v = rest.split('~').next().unwrap_or("");
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    None
}

/// A calendar chip's owner-key writer: the event uid mark plus, for an app-calendar GROUP chip, its
/// `data-owner` (`rowData.owner`, `calendar-grid-rows.js:108`) as `~g<owner>`. The painted title is
/// CLAMPED (`"Chores · 1"` -> `"Cho"` in a narrow cell), so the group cannot be read back off the
/// text; the mark is the identity. Style lookups keep the CLEAN key, exactly like a uid mark.
pub struct ChipOwn {
    gtok: String,
}

impl ChipOwn {
    pub fn new(ev: &Value, group: bool) -> ChipOwn {
        let gtok = if group {
            ev["own"].as_str().filter(|o| !o.is_empty()).map(|o| format!("{GROUP_MARK}{o}")).unwrap_or_default()
        } else {
            String::new()
        };
        ChipOwn { gtok }
    }

    /// `key` (clean) with the group token and `uid` marked into its last segment.
    pub fn mark(&self, key: &str, uid: Option<&str>) -> String {
        if self.gtok.is_empty() {
            mark(key, uid)
        } else {
            mark(&format!("{key}{}", self.gtok), uid)
        }
    }
}

/// The uid an owner key carries, wherever in its path the mark sits (a text run under a marked
/// element inherits nothing — its own path carries the marked ancestor).
pub fn uid_of(owner: &str) -> Option<String> {
    for seg in owner.split('>') {
        let Some(i) = seg.find(MARK) else { continue };
        let hex = &seg[i + MARK.len()..];
        if hex.is_empty() || hex.len() % 2 != 0 {
            return None;
        }
        let mut bytes = Vec::with_capacity(hex.len() / 2);
        for p in hex.as_bytes().chunks(2) {
            let hi = (p[0] as char).to_digit(16)?;
            let lo = (p[1] as char).to_digit(16)?;
            bytes.push((hi * 16 + lo) as u8);
        }
        return String::from_utf8(bytes).ok();
    }
    None
}

/// `startOfWeek(today) - weeksAbove*7` — the first built week's start, the origin every grid cell
/// is addressed from (`calendar-grid-rows.js:6-9`; the same rule `build_calendar_plan` uses).
pub fn week_start(z: &Zone, cfg: &PlanConfig, today_ms: i64) -> i64 {
    let t0 = cal_dates::start_of_day(z, today_ms);
    cal_dates::add_days(z, cal_dates::start_of_week(z, t0, cfg.first_day_of_week), -cfg.weeks_above * 7)
}

/// One event of the dashboard payload, as a chip tap can name it: the day it is drawn on, its
/// title, its local start (only for a timed row) and its `uid`.
#[derive(Debug)]
struct Row {
    d: i64,
    title: String,
    time: Option<String>,
    all_day: bool,
    uid: String,
}

/// The uid of every event a calendar chip can stand for, keyed by what the CHIP itself is drawn
/// with (`calendar-grid-rows.js:110-120`: the cell's day, the title run, the `HH:MM` run, the
/// all-day flag). Built from the same payload `chip_events` fed the builder, so a chip can only
/// ever resolve to the cache row it was painted from.
#[derive(Debug, Default)]
pub struct UidIndex {
    rows: Vec<Row>,
}

impl UidIndex {
    /// `events` = the dashboard payload's chip rows (`kiosk::scene::chip_events`: `d` day offset,
    /// `h`/`mi` local start, `allDay`, `title`, `uid`). `clock24` must be the chips' own: a timed
    /// chip is matched by its painted time, so a mismatch leaves every timed event untappable.
    pub fn new(events: &[Value], clock24: bool) -> UidIndex {
        let rows = events
            .iter()
            .filter_map(|e| {
                let uid = e["uid"].as_str().unwrap_or("").to_string();
                let all_day = e["allDay"].as_bool().unwrap_or(false);
                let time = (!all_day).then(|| crate::data::sunfmt::hm2(e["h"].as_i64().unwrap_or(0) as u32, e["mi"].as_i64().unwrap_or(0) as u32, clock24));
                Some(Row {
                    d: e["d"].as_i64()?,
                    title: e["title"].as_str().unwrap_or("").to_string(),
                    time,
                    all_day,
                    uid,
                })
            })
            .collect();
        UidIndex { rows }
    }

    /// The uid of the chip on day offset `d` drawn with `title` (`(no title)` for an untitled
    /// event, exactly the chip's own fallback) and `time` (`Some("HH:MM")` on a timed chip, `None`
    /// on an all-day one). `None` = no payload row looks like that chip: the tap has no event.
    pub fn chip(&self, d: i64, title: &str, time: Option<&str>) -> Option<&str> {
        let title = if title.is_empty() { "(no title)" } else { title };
        self.rows
            .iter()
            .find(|r| r.d == d && r.title == title && r.all_day == time.is_none() && r.time.as_deref() == time)
            .map(|r| r.uid.as_str())
            .filter(|u| !u.is_empty())
    }
}

/// The uid of a `render_agenda` row: field 2 of its `data.agendaKey`
/// (`event:<day>|<stableKey>|<start>|<end>|<title>|<ordinal>`), i.e. 1.5.26's `stableKey` — the
/// `uid || id || calendarId || calId` chain `AgendaEvent::stable_key` implements. Empty/absent
/// (`event:<day>||…`, or the `.empty` row's `empty:<day>` key) = no event identity.
pub fn agenda_uid(row: &Value) -> Option<String> {
    let key = row.get("data")?.get("agendaKey")?.as_str()?;
    let rest = key.strip_prefix("event:")?;
    let (rest, _ordinal) = rest.rsplit_once('|')?;
    let (_day, rest) = rest.split_once('|')?;
    let (stable, _tail) = rest.split_once('|')?;
    (!stable.is_empty()).then(|| stable.to_string())
}
