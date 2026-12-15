//! The console's LIVE feeds, both of which 1.5.26 takes from the DASHBOARD's own client state:
//!
//! * the Overview "Data freshness" rows — `["Calendar data",ago(lastCalOK)]`,
//!   `["Weather data",ago(lastWxOK)]`, `["Events loaded",String(EVENTS.length)]`
//!   (`control-status-health.js:42-44`) — fed from the live loader (`control_route::seed_live`),
//!   NOT from the control server's payload;
//! * `previewAlertBanner()` (`settings-alerts.js:130-140`): the test alert the Display card's
//!   `Preview alert` press asks the frame loop to raise, and its 15 s self-removal.
//!
//! Pinned clock only (`NOW`), synthetic data only. Mutations that must bite: dropping the loader
//! stamp (every row would read `never`) and dropping the event count (the row would read `0`).
use dashgo_kiosk::data::control_api::{freshness_rows, Fresh};
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Settings};
use dashgo_kiosk::data::{DashboardData, SourceError};
use dashgo_kiosk::kiosk::alertbar::{AlertBar, PREVIEW_EVENT};
use dashgo_kiosk::kiosk::control_route::{fresh_of, live, record_live};

/// The pinned wall clock (`tests/idle_type.rs`'s `CLOCK`), a local noon — nowhere near the night
/// dim window, so nothing here depends on when the suite runs.
const NOW: i64 = 1_797_000_000_000;

fn event(title: &str) -> CalendarEvent {
    CalendarEvent {
        id: String::new(),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: NOW,
        end_ms: None,
        all_day: false,
        uid: String::new(),
        app_owner: String::new(),
        cal_name: "Household".into(),
        cal_color: String::new(),
        cal_owner: String::new(),
        raw: serde_json::Value::Null,
    }
}

/// The dashboard's own loaded state: two fictional events and a settings document.
fn data() -> DashboardData {
    let mut d = DashboardData::default();
    d.events = EventsCache { version: 11, events: vec![event("Harbour clean-up"), event("Lantern walk")], ..EventsCache::default() };
    d.settings = Settings::from_value(&serde_json::json!({ "clock24": true, "rowHeight": 245 }));
    d
}

#[test]
fn the_freshness_rows_come_from_the_live_loader_state() {
    let d = data();
    let l = record_live(&d, NOW);
    // `lastCalOK` / `lastWxOK` move on an accepted load; `EVENTS.length` is the loaded array.
    assert_eq!(l.fresh.cal_ok_ms, Some(NOW));
    assert_eq!(l.fresh.wx_ok_ms, Some(NOW));
    assert_eq!(l.fresh.events, 2, "String(EVENTS.length)");
    assert_eq!(l.settings.as_ref().map(|s| s.raw.get("rowHeight").and_then(|v| v.as_i64())), Some(Some(245)));

    // `ago(lastCalOK)` = the console's ONE age string (`control_api::age_label`, FX96 item 11):
    // `never` / `just now` under a minute / `Nm ago`, `Nh ago`, `Nd ago`. A load stamped at NOW is
    // zero seconds old, so it reads `just now`, never `0m ago`.
    let rows = freshness_rows(&l.fresh, NOW);
    assert_eq!((rows[0].label.as_str(), rows[0].value.as_str()), ("Calendar data", "just now"));
    assert_eq!((rows[1].label.as_str(), rows[1].value.as_str()), ("Weather data", "just now"));
    assert_eq!((rows[2].label.as_str(), rows[2].value.as_str()), ("Events loaded", "2"));
    let rows = freshness_rows(&l.fresh, NOW + 12 * 60_000);
    assert_eq!(rows[0].value, "12m ago");
    let rows = freshness_rows(&l.fresh, NOW + 3 * 3_600_000);
    assert_eq!(rows[1].value, "3h ago");

    // The open path reads the same record (the console is opened from a tap with no data in scope).
    let seen = live().expect("a recorded load");
    assert_eq!(seen.fresh.events, 2);
    assert!(seen.settings.is_some());
}

/// A source that failed this round keeps its PREVIOUS stamp — `lastCalOK` only moves when its own
/// fetch succeeded (`calendar-data.js` sets it inside the success branch).
#[test]
fn a_failed_source_keeps_its_previous_stamp() {
    let prev = Fresh { cal_ok_ms: Some(NOW - 600_000), wx_ok_ms: None, events: 7, boot_ms: Some(NOW - 3_600_000) };
    let mut bad = data();
    bad.errors = vec![SourceError { source: "weather", detail: "503".into() }];
    let f = fresh_of(&bad, &prev, NOW);
    assert_eq!(f.cal_ok_ms, Some(NOW), "the calendar load succeeded");
    assert_eq!(f.wx_ok_ms, None, "the weather load failed: the row still reads `never`");
    assert_eq!(f.events, 2);
    assert_eq!(f.boot_ms, Some(NOW - 3_600_000), "BOOT_TS is the page's own start, set once");
    let rows = freshness_rows(&f, NOW);
    assert_eq!(rows[1].value, "never");

    // A failed EVENTS fetch keeps the last count instead of claiming 0.
    let mut noe = data();
    noe.events.events.clear();
    noe.errors = vec![SourceError { source: "events", detail: "boom".into() }];
    assert_eq!(fresh_of(&noe, &prev, NOW).events, 7);
}

#[test]
fn the_preview_alert_is_the_js_literal_and_removes_itself_after_15s() {
    let mut bar = AlertBar::with_alerts(vec![dashgo_kiosk::data::alerts::Alert {
        event: "Coastal wind advisory".into(), severity: "severe".into(), ..Default::default()
    }]);
    bar.preview(NOW);
    // `ALERTS=[fake,...ALERTS.filter(a=>!a._test)]` — the preview is FIRST and `ALERT_IDX=0`.
    assert_eq!(bar.idx, 0);
    assert_eq!(bar.alerts.len(), 2);
    let p = &bar.alerts[0];
    assert_eq!(p.event, PREVIEW_EVENT);
    assert_eq!(p.event, "Test Alert \u{2014} Preview", "settings-alerts.js:131");
    assert_eq!(p.headline, "This is only a preview.");
    assert_eq!(p.area, "This dashboard");
    assert_eq!(p.severity, "extreme");
    assert!(p.desc.starts_with("The banner shows live National Weather Service watches"));
    assert_eq!(p.ends_ms, Some(NOW + 15 * 60_000), "ends:new Date(Date.now()+15*60000)");

    // A second press replaces the test alert instead of stacking a clone.
    bar.preview(NOW + 1_000);
    assert_eq!(bar.alerts.len(), 2);

    // The 15 s timer (`setTimeout(…,15000)`): not yet at +14.9 s, gone at +15 s.
    let woke = bar.next_wake(1_000, NOW + 1_000);
    assert!(woke.is_some(), "the loop must wake for the preview's removal");
    assert!(!bar.expire_preview(NOW + 15_900));
    assert_eq!(bar.alerts.len(), 2);
    assert!(bar.expire_preview(NOW + 16_000));
    assert_eq!(bar.alerts.len(), 1);
    assert_eq!(bar.alerts[0].event, "Coastal wind advisory");
    assert!(!bar.expire_preview(NOW + 60_000), "expiring twice is inert");
}
