//! FX75 (Q24) gate: a family-board summary whose `urgentCount` is NEGATIVE must not show the
//! urgent footer.
//!
//! 1.5.26 (`family-board-footer.js:6-38`) tests `!Number(summary.urgentCount)` for the mode — a
//! negative count is truthy, so the footer shows — and then floors the label at 1
//! (`Math.max(1, Number(v) || 1)`), so a nonsense `-2` reads "1 urgent note". The fixture replay
//! in `layout_fit_dock.rs` still pins that arithmetic inside `layout::family_footer`; this test
//! pins the FX75 production seam (`scene_build::famfooter::plan`), where the count is clamped to 0
//! before the mode decision, so the footer hides exactly like a 0 count.
use dashgo_kiosk::layout::family_footer::{self as spec, FooterSeam, Mode};
use dashgo_kiosk::scene_build::famfooter;
use serde_json::{json, Value};

fn summary(urgent: Value, dm: &str) -> Value {
    json!({ "displayMode": dm, "showUrgentAlertsOnDashboard": true, "urgentCount": urgent })
}

/// The lane the footer lives in (`#compliment`), wide enough for the `message` card.
const LANE: [f64; 4] = [0.0, 900.0, 900.0, 80.0];

#[test]
fn negative_urgent_count_hides_the_footer() {
    // The 1.5.26 verdict this fix deliberately leaves: a negative count SHOWS, labelled "1".
    let dm = json!("message");
    let show = json!(true);
    let neg = json!(-2);
    let seam = FooterSeam { present: true, display_mode: &dm, urgent: &neg, show: &show, lane_present: true, lane_width: 900.0, health_visible: false };
    assert_eq!(spec::footer_mode(&seam), "message", "1.5.26 shows the card for urgentCount -2");
    let aria = spec::footer_render(&seam)["root"]["aria"].as_str().unwrap().to_string();
    assert_eq!(aria, "Open Family Message Board: 1 urgent note. ", "1.5.26 floors -2 to one note");

    // FX75: the production plan clamps first, so every negative/junk count behaves like 0.
    for u in [json!(-2), json!(-1), json!(-0.5), json!("-3")] {
        for dm in ["alert", "message"] {
            let p = famfooter::plan(LANE, 1920.0, 1080.0, "standard", 300.0, 0.0, &summary(u.clone(), dm));
            assert_eq!(p.mode, Mode::None, "urgentCount {u} (dm {dm}) must hide the footer");
            assert_eq!(p.footer_w, 0.0, "no footer box for urgentCount {u}");
            assert!(p.comptext_pad_x.is_none(), "no lane reflow for urgentCount {u}");
        }
    }
    // 0 / missing / null / non-numeric are the same "no urgent notes".
    for u in [json!(0), json!(null), json!(""), json!("abc")] {
        let p = famfooter::plan(LANE, 1920.0, 1080.0, "standard", 300.0, 0.0, &summary(u.clone(), "alert"));
        assert_eq!(p.mode, Mode::None, "urgentCount {u} hides the footer");
    }
    // A real count still shows, in both intents (unchanged behaviour).
    assert_eq!(famfooter::plan(LANE, 1920.0, 1080.0, "standard", 300.0, 0.0, &summary(json!(1), "alert")).mode, Mode::Alert);
    assert_eq!(famfooter::plan(LANE, 1920.0, 1080.0, "standard", 300.0, 0.0, &summary(json!(2), "alert")).mode, Mode::Alert);
    assert_eq!(famfooter::plan(LANE, 1920.0, 1080.0, "standard", 300.0, 0.0, &summary(json!(2), "message")).mode, Mode::Message);
    assert_eq!(famfooter::plan(LANE, 1920.0, 1080.0, "standard", 300.0, 0.0, &summary(json!("3"), "alert")).mode, Mode::Alert);
    // A narrow lane still degrades `message` to the touch-safe badge.
    let narrow = [0.0, 900.0, 400.0, 80.0];
    assert_eq!(famfooter::plan(narrow, 1024.0, 600.0, "compact", 200.0, 0.0, &summary(json!(2), "message")).mode, Mode::Alert);
}
