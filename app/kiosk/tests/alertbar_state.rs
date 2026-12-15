//! R7-alertbar state machine + painter geometry — the `alertDisplayMode` port
//! (`settings-alerts.js:72-78`) and the banner/tab box rules, exercised WITHOUT a capture.
//!
//! Every case below is a branch of the JS function, quoted in the test name. The docked machine is
//! what the HIDE button writes and what the tab undoes, so a regression here silently either hides a
//! live warning or leaves a muted bar on screen — both are product bugs, not layout nits.
use std::cell::RefCell;

use dashgo_kiosk::data::alerts::Alert;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::alertbar::{bar_text, build_alert_banner, display_mode, sev_paint, tab_label, AlertDisplay, Mode};
use dashgo_kiosk::time::tz::Zone;
use serde_json::json;

fn alert(sev: &str, event: &str) -> Alert {
    Alert { event: event.into(), severity: sev.into(), ..Alert::default() }
}

const BODY: &str = "html.profile-lite[0]>body[0]";

fn replay() -> RefCell<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must point at the dev device font dir");
    RefCell::new(Replay::new(load_faces(&dir)))
}

// --- alertDisplayMode ---------------------------------------------------------------------

#[test]
fn empty_list_is_hidden() {
    assert_eq!(display_mode(&[], &AlertDisplay::default(), false, 1_000), Mode::Hidden);
}

#[test]
fn muted_until_wins_over_a_live_alert() {
    let a = [alert("severe", "X")];
    let set = AlertDisplay { muted_until_ms: 5_000, ..AlertDisplay::default() };
    assert_eq!(display_mode(&a, &set, false, 4_999), Mode::Hidden);
    // `now < mutedUntil` is a strict comparison: at the deadline exactly, the bar is back.
    assert_eq!(display_mode(&a, &set, false, 5_000), Mode::Bar);
}

#[test]
fn a_test_preview_bypasses_the_mute() {
    // `hasPreview` is the `alerts.some(a=>a._test)` gate (`:73`) — a preview shows through a mute.
    let a = [alert("extreme", "Test Alert")];
    let set = AlertDisplay { muted_until_ms: 9_999, ..AlertDisplay::default() };
    assert_eq!(display_mode(&a, &set, true, 1_000), Mode::Bar);
}

#[test]
fn docked_holds_at_or_below_the_docked_rank() {
    let a = [alert("severe", "X")];
    let set = AlertDisplay { docked: true, docked_rank: 3, ..AlertDisplay::default() };
    assert_eq!(display_mode(&a, &set, false, 0), Mode::Docked);
}

#[test]
fn a_higher_severity_alert_pops_the_bar_back_out() {
    // `maxRank <= alertsDockedRank` — one step up (severe 3 -> extreme 4) re-opens the banner.
    let a = [alert("extreme", "Tornado Warning")];
    let set = AlertDisplay { docked: true, docked_rank: 3, ..AlertDisplay::default() };
    assert_eq!(display_mode(&a, &set, false, 0), Mode::Bar);
}

#[test]
fn a_preview_bypasses_the_dock_too() {
    let a = [alert("severe", "Test Alert")];
    let set = AlertDisplay { docked: true, docked_rank: 9, ..AlertDisplay::default() };
    assert_eq!(display_mode(&a, &set, true, 0), Mode::Bar);
}

#[test]
fn docked_rank_defaults_to_zero() {
    // `alertsDockedRank||0`: a minor alert (rank 1) re-opens the bar, an unknown one (rank 0) does not.
    let set = AlertDisplay { docked: true, docked_rank: 0, ..AlertDisplay::default() };
    assert_eq!(display_mode(&[alert("minor", "X")], &set, false, 0), Mode::Bar);
    assert_eq!(display_mode(&[alert("unknown", "X")], &set, false, 0), Mode::Docked);
}

#[test]
fn not_docked_is_always_the_bar() {
    assert_eq!(display_mode(&[alert("minor", "X")], &AlertDisplay::default(), false, 0), Mode::Bar);
}

// --- labels and colours --------------------------------------------------------------------

#[test]
fn tab_label_is_singular_for_one_alert() {
    assert_eq!(tab_label(1), "ALERT");
    assert_eq!(tab_label(2), "2 ALERTS");
    assert_eq!(tab_label(12), "12 ALERTS");
}

#[test]
fn severity_classes_are_the_css_backgrounds() {
    // `weather-alerts.css:35-42`. D52 dropped the Lite Extreme override
    // (`popups-alerts-maps.css:233-236`: `#b81732` + a 2 px inset ring), so `extreme` resolves to
    // the one Balanced paint on every device.
    let cases = [
        ("extreme", "#a3122a", "#fff"),
        ("severe", "#b3401f", "#fff"),
        ("moderate", "#9a6b14", "#fff"),
        ("minor", "#5d5a2a", "#f4f0d8"),
        ("unknown", "#5d5a2a", "#f4f0d8"),
        // `sevClass` maps a garbage severity to `sev-unknown` (`:100`), never to the raw string.
        ("tornado", "#5d5a2a", "#f4f0d8"),
    ];
    for (sev, bg, fg) in cases {
        let p = sev_paint(sev);
        assert_eq!((p.bg, p.fg), (bg, fg), "sev_paint({sev:?})");
        // The Balanced paint keeps the outer drop shadow; the Lite inset ring is gone for good.
        assert!(!p.shadow.starts_with("inset"), "sev_paint({sev:?}) must not carry the lite ring");
    }
}

#[test]
fn bar_text_is_upper_cased_event_plus_until_plus_count() {
    let z = Zone::load_named("America/Chicago");
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 34, 0, false);
    let ends = z.utc_from_local_pick(2026, 11, 19, 17, 0, 0, false);
    let mut a = alert("severe", "Severe Thunderstorm Warning");
    a.ends_ms = Some(ends);
    assert_eq!(bar_text(&a, 0, 1, now, &z), "SEVERE THUNDERSTORM WARNING \u{b7} until 17:00");
    // More than one alert appends the rotation index (`:115`), 1-based.
    assert_eq!(bar_text(&a, 0, 3, now, &z), "SEVERE THUNDERSTORM WARNING \u{b7} until 17:00  (1/3)");
    assert_eq!(bar_text(&a, 4, 3, now, &z), "SEVERE THUNDERSTORM WARNING \u{b7} until 17:00  (2/3)");
    // No end time => no "until" suffix at all (`fmtUntil` returns "").
    let b = alert("severe", "High Wind Watch");
    assert_eq!(bar_text(&b, 0, 1, now, &z), "HIGH WIND WATCH");
    // Another day takes the `FMT.popDay` prefix.
    let tomorrow = z.utc_from_local_pick(2026, 11, 20, 4, 0, 0, false);
    let mut c = alert("moderate", "Flash Flood Watch");
    c.ends_ms = Some(tomorrow);
    assert_eq!(bar_text(&c, 0, 1, now, &z), "FLASH FLOOD WATCH \u{b7} until Fri, Nov 20 04:00");
}

// --- geometry rules ------------------------------------------------------------------------

#[test]
fn a_long_event_clamps_to_two_lines_and_tall() {
    let rp = replay();
    let z = Zone::load_named("America/Chicago");
    let now = z.utc_from_local_pick(2026, 11, 19, 12, 0, 0, false);
    let a = alert("severe", "Severe Thunderstorm Warning Extended Advisory For The Sample County Region With Additional Detail About The Timing And The Expected Impacts Of The Storm System Including Damaging Wind Gusts Large Hail And A Risk Of Brief Tornadoes Through The Late Afternoon");
    let base = Scene::from_json(&json!({ "bodyBg": "rgb(10,10,13)", "items": [] }));
    let b = {
        let mut r = rp.borrow_mut();
        build_alert_banner(std::slice::from_ref(&a), 0, Mode::Bar, "lite", 1920.0, BODY, now, &z, &mut r, false)
    };
    // `-webkit-line-clamp:2`: two runs, never three, and the bar grows by the second 26 px line.
    let runs = dashgo_kiosk::scene_build::text_runs(&base.with_items(b.items.clone()))
        .into_iter()
        .filter(|(o, _, _, _)| o.contains("span.abtxt"))
        .count();
    assert_eq!(runs, 2, "the clamp paints exactly two lines (got {runs})");
    let bar = b.bar.expect("the bar box");
    assert!((bar[3] - 72.0).abs() < 0.01, "a two-line bar is 10+2*26+10 = 72 px, got {}", bar[3]);
}
