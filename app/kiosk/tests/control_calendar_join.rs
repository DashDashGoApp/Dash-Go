//! FX16 (2) — "… · 0 two-way synced" on the Calendars page.
//!
//! The owner: "It looked like it showed 0 two-way sync but I believe the underlying Go should be
//! two way synced on at least 1 of the calendars, if not 2."
//!
//! Root cause: the server canonicalises the two sides of the Calendar Manager's join differently.
//! `calendars[].url` is Go's `SourceIdentity` — trimmed, cleaned and **lowercased**
//! (`app/internal/calendar/manifest.go:26-39`), while `privateCalendars.selected[].source` is the
//! vdirsyncer map's own `calendars/<name>.<color>.<tag>.ics`, in its ORIGINAL case
//! (`private_calendar_controls.go:80-85` → `privateCalendarSource`). 1.5.26's `EnrichRows`
//! (`control-calendars.js:157-171`) — and the native port — compared them with exact string
//! equality, so `calendars/Home.1a2b3c.4d5e6f.ics` never met `calendars/home.1a2b3c.4d5e6f.ics`.
//! Every private twin was dropped: `privateSelected` stayed false, the summary counted 0 two-way,
//! the rows read "Local"/"View-only", and the private card could not find its writeback
//! registration (`Writeback::registered`) either.
mod common;

use dashgo_kiosk::data::calendars_api::{Manage, Row, Writeback};

fn manage() -> Manage {
    Manage::from_value(&common::device_manage())
}

/// The summary is the page's own headline (`ctrlCalendarManagerSummary`): 14 calendars, 9 shown,
/// and the two private CalDAV mirrors are two-way synced.
#[test]
fn the_manager_summary_counts_the_two_way_private_calendars() {
    let m = manage();
    let s = Row::summary(&m.rows);
    assert_eq!(s, "14 calendars \u{00b7} 9 shown on dashboard \u{00b7} 2 two-way synced", "summary: {s}");
    // The two-way count is the JOIN: `privateCalendars.selected` rows that are writable.
    assert_eq!(m.private.selected.len(), 2);
    assert!(m.private.selected.iter().all(|r| r.writable));
}

/// The enriched rows carry their private twin: provider label, Two-way access, Healthy health and
/// the `twoway` badge class the page paints from.
#[test]
fn each_private_mirror_row_reads_two_way_and_healthy() {
    let m = manage();
    for name in ["Home", "Work"] {
        let r = m.rows.iter().find(|r| r.name.eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("{name} row"));
        assert!(r.private_selected, "{name}: the private twin joined");
        assert!(r.private_writable, "{name}: writable");
        assert_eq!(r.access_label(), "Two-way", "{name}: access badge");
        assert_eq!(r.source_label(), "iCloud / CalDAV", "{name}: provider badge");
        assert_eq!(r.health_label(), "Healthy", "{name}: health badge");
        assert_eq!(r.detail(), "iCloud / CalDAV \u{00b7} Two-way", "{name}: detail line");
        // `ctrlCalendarManagerBadges`: `shown`, `source`, `twoway`, `healthy`.
        assert!(r.enabled, "{name}: shown on the dashboard");
    }
}

/// The private CONNECTIONS card (`control-private-calendars.js:53-66`): both selected calendars must
/// present as a healthy Two-way source, not "Writeback registration required" — the registration
/// document spells the same calendar's source differently too.
#[test]
fn both_private_calendars_present_as_two_way_in_their_own_card() {
    let m = manage();
    for r in &m.private.selected {
        let reg = m.writeback.registered(&r.source);
        let (kind, label, detail) = r.presentation(m.writeback.enabled, reg.is_some(), reg.unwrap_or(false));
        assert_eq!((kind, label), ("healthy", "Two-way"), "{}: {detail}", r.name);
        assert_eq!(detail, "iCloud / CalDAV \u{00b7} Dash-Go can send approved changes");
        assert!(!r.health_attention(), "{}: no attention badge", r.name);
    }
}

/// The join must not become a fuzzy matcher: a DIFFERENT calendar that merely looks similar is still
/// not the same source, and the registration lookup keeps working for a plain local calendar.
#[test]
fn identity_matching_does_not_join_unrelated_calendars() {
    let m = manage();
    let feed = m.rows.iter().find(|r| r.url == "calendars/feed1.ics").expect("a local row");
    assert!(!feed.private_selected, "a local .ics is not a private mirror");
    assert_eq!(feed.access_label(), "Local");
    let wb = Writeback { enabled: true, require_pin: false, calendars: vec![("calendars/Other.1.2.ics".into(), true)], last_detail: String::new() };
    assert_eq!(wb.registered("calendars/home.1a2b3c.4d5e6f.ics"), None);
    assert_eq!(wb.registered("calendars/other.1.2.ics"), Some(true), "case-insensitive identity");
}
