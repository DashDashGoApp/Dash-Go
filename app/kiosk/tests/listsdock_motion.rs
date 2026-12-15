//! T5 — the Lists-dock ticker's MARQUEE as a pure function of time, plus the move/rest decision
//! (`lists-dock.css:52-57` keyframes, `lists-dock.js:296-303` `dashboardListsDockMeasureTicker`).
//!
//! The scene build paints the RESTING frame (transform `translate3d(0,0,0)`), which is what a tap
//! paints first and what the `dock` capture witnesses (at 1920x1080 the joined text does not
//! overflow, so `is-moving` is not even set). A live kiosk that wants the crawl samples
//! [`crawl_offset`] once per frame — the loop hook itself is the kiosk's wiring, not this module.
use dashgo_kiosk::scene_build::listsdock_ticker::{collapse, crawl_offset, is_moving, text};
use serde_json::json;

/// `@keyframes listsdock-ticker-crawl{from{translate3d(0,0,0)} to{translate3d(-50%,0,0)}}` with
/// `animation:... var(--listsdock-ticker-seconds,42s) linear infinite` — `-50%` of the TRACK (two
/// copies), so the offset is `-track_w/2 * phase` and the loop is seamless at every period.
#[test]
fn marquee_position_is_a_linear_sawtooth() {
    let track = 2400.0;
    for secs in [28.0, 42.0, 90.0] {
        assert_eq!(crawl_offset(track, secs, 0.0), 0.0, "t=0 is the resting frame (the `from` keyframe)");
        assert!((crawl_offset(track, secs, secs / 2.0) + track / 4.0).abs() < 1e-9, "half way is -25 % of the track");
        // The `to` keyframe equals the next cycle's start: one copy's advance, then it wraps.
        assert!((crawl_offset(track, secs, secs) - 0.0).abs() < 1e-9, "one full period wraps to 0 (seamless)");
        assert!((crawl_offset(track, secs, secs * 1.25) + track * 0.125).abs() < 1e-9, "phase continues past one period");
        // Monotone leftward inside one period.
        let a = crawl_offset(track, secs, secs * 0.2);
        let b = crawl_offset(track, secs, secs * 0.7);
        assert!(b < a, "the track always crawls left ({a} -> {b})");
    }
    // A degenerate duration paints nothing moving: no NaN, no divide-by-zero.
    assert_eq!(crawl_offset(track, 0.0, 5.0), 0.0);
    assert_eq!(crawl_offset(f64::NAN, 42.0, 5.0), 0.0);
}

/// The decision (`lists-dock.js:298-302`): `needed = ceil(copy.scrollWidth) + 48`; the ticker only
/// moves when that exceeds the viewport's client width. The dock capture's numbers at 1920x1080
/// are the REST case (copy 1192.5 px in a 1659.9 px viewport) — the frame this gate paints.
#[test]
fn rest_vs_moving() {
    assert!(!is_moving(1192.5, 1659.875), "the owner's viewport: 1240.5 <= 1659.9 -> no marquee");
    assert!(!is_moving(1611.0, 1659.875), "exactly 48 px of slack still rests");
    assert!(is_moving(1612.0, 1659.875), "one pixel less of slack starts the crawl");
}

/// The painted text: the JS separator is `"  •  "` (`lists-dock.js:277`) but `white-space:nowrap`
/// collapses every whitespace run, and the capture's glyph runs witness single spaces. COMPLETED
/// tasks never reach the ticker (`:268`) and the 12-item cap is applied (`:22`).
#[test]
fn ticker_text_and_filters() {
    assert_eq!(collapse("a   b\n c"), "a b c");
    let summary = json!({"totalOpenCount": 2, "slots": [
        {"slot": "s1", "listId": "l1", "title": "Home  Chores", "items": [
            {"id": "t1", "title": "Water  the plants", "status": "notStarted"},
            {"id": "t2", "title": "Clean the filter", "status": "completed"}
        ]}
    ]});
    let t = text(&summary);
    assert_eq!(t, "Home Chores · Water the plants");
    assert!(!t.contains("Clean the filter"), "a completed task is filtered out");
    assert!(!t.contains("  "), "the join's double spaces collapse before shaping");
    // An all-completed summary has nothing to paint.
    let empty = json!({"totalOpenCount": 0, "slots": [{"slot": "s", "listId": "l", "title": "X", "items": []}]});
    assert_eq!(text(&empty), "");
}
