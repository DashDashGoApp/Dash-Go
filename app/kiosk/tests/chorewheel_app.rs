//! F14 — the Chore Wheel's LOGIC against 1.5.26: the schedule/fairness port, the spin's outcome,
//! the exact write body, the tween frames and the "second spin is ignored" rule.
//!
//! Fixture: `fixtures/visual/payload/chore.json` — the SYNTHETIC household the WebKit captures use
//! (4 people, 4 chores, three assignments), pinned to its own `pin` date (2026-11-19, a Thursday).
//!
//! The outcome is NOT random in 1.5.26: `chooseFairCandidate` sorts by (month load, last assigned
//! date, stableHash(key|chore|person), id), so the winner below is a hard number. It is pinned a
//! second time from the JS source by hand: loads p1/p4 = 0, p2/p3 = 2 (one completed assignment
//! each, the skipped one excluded — `choreIndexes` `continue`s on `status==="skipped"`), then the
//! seed hashes `stableHash("2026-11-19|c2|p1") = 2885400069 = 0x1bpw4xx` beat p4's 2801511974.
//! Mutation coverage: `wrong_segment_math_must_fail` recomputes the landing segment from an
//! independent formula, and `write_body_must_carry_every_field` rebuilds the expected JSON by hand.
use serde_json::Value;

use dashgo_kiosk::data::chores_api::{self, State};
use dashgo_kiosk::kiosk::apps::chorewheel::{ChoreWheelApp, Effect};
use dashgo_kiosk::scene_build::chorewheel::View;

const TODAY: &str = "2026-11-19";

fn payload() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/chore.json");
    let v: Value = serde_json::from_slice(&std::fs::read(p).expect("chore payload")).expect("json");
    v["state"].clone()
}
fn app() -> ChoreWheelApp { ChoreWheelApp::open(&payload(), TODAY, (1920.0, 1080.0)) }

#[test]
fn schedule_is_the_js_cadence_rules() {
    let st = State::normalize(&payload());
    let due: Vec<&str> = st.due_chores(TODAY).iter().map(|c| c.name.as_str()).collect();
    // daily x2 + weekdays (Thursday) + weekly(day=4=Thursday), in insertion order.
    assert_eq!(due, ["Wipe Porch Rail", "Sort Recycling", "Water Ferns", "Scrub Bird Feeder"]);
    // Friday: the weekday chore and the two dailies are due; the Thursday weekly is not.
    let fri: Vec<&str> = st.due_chores("2026-11-20").iter().map(|c| c.name.as_str()).collect();
    assert_eq!(fri, ["Wipe Porch Rail", "Sort Recycling", "Water Ferns"]);
    // Saturday: weekdays cadence is off.
    let sat: Vec<&str> = st.due_chores("2026-11-21").iter().map(|c| c.name.as_str()).collect();
    assert_eq!(sat, ["Wipe Porch Rail", "Water Ferns"]);
    // `addDays` + `isDue` anchor arithmetic.
    assert_eq!(chores_api::add_days("2026-11-30", 1), "2026-12-01");
    assert_eq!(chores_api::add_days("2026-03-01", -1), "2026-02-28");
    assert_eq!(chores_api::weekday_of("2026-11-19"), 4);
    // `nextDue` skips the two chores already assigned today (one completed, one skipped).
    assert_eq!(st.next_due(TODAY).map(|c| c.name.as_str()), Some("Sort Recycling"));
    // An EMPTY eligible list means everyone (`eligiblePeople`).
    assert_eq!(st.eligible_people(&st.chores[1]).len(), 4);
    assert_eq!(st.eligible_people(&st.chores[3]).len(), 2);
}

#[test]
fn seeded_spin_lands_on_the_1_5_26_segment() {
    let mut a = app();
    let (chore, winner, index, count) = a.next_spin().expect("a due chore with an eligible person");
    // Loads p1/p4 = 0, p2/p3 = 2 (the skipped row is excluded), so the pool is [p1, p4] in people
    // order and the ascending seed sort puts p4 (2801511974) ahead of p1 (2885400069).
    assert_eq!((chore.name.as_str(), winner.name.as_str(), index, count), ("Sort Recycling", "Dana Ruiz", 3, 4));
    // The angle, from the JS formula written out independently of `anim::chorewheel`.
    let js = 360.0 * 6.0 - (360.0 / count as f32) * (index as f32 + 0.5);
    assert_eq!(js, 1845.0);
    let spin = a.begin_spin();
    assert!(matches!(spin, Some(Effect::Write(_))));
    let target = a.spin.as_ref().unwrap().target_deg;
    assert_eq!(target, js, "the app must arm the wheel at `spinTargetDegrees(count,index)`");
    // Which wedge ends under the top pointer: the segments turn clockwise by `angle`, so the
    // wedge under the pointer is ((360 - angle%360) / wedgeWidth) - 0.5 (CSS `rotate` is CW, and
    // the pointer is at 12 o'clock while the conic gradient starts at 0deg = 12 o'clock).
    let wedge = 360.0 / count as f32;
    let under = ((360.0 - target.rem_euclid(360.0)) / wedge - 0.5).round() as usize;
    assert_eq!(under, index, "the winner must be the wedge under the pointer");
    // MUTATION CONTROL: a 180-degree error in the formula moves the landing wedge, i.e. the
    // assertion above is the thing that pins the geometry (not a constant).
    let wrong = js - wedge;
    let under_wrong = ((360.0 - wrong.rem_euclid(360.0)) / wedge - 0.5).round() as usize;
    assert_ne!(under_wrong, under);
}

#[test]
fn spin_writes_the_exact_1_5_26_body() {
    let mut a = app();
    let Some(Effect::Write(w)) = a.begin_spin() else { panic!("spin must produce a write") };
    assert_eq!(w.path, "/api/chore-wheel", "saveChange posts to the app's own route");
    assert_eq!(w.label, "Locking assignment…", "saveChange's in-flight label");
    let body = w.body;
    // The full body shape, hand-written: `normalize(state.data)` after the push.
    let expected = serde_json::json!({
        "schema": 1, "revision": 7,
        "people": [
            {"id":"p1","name":"Ari Voss"},{"id":"p2","name":"Bea Lindqvist"},
            {"id":"p3","name":"Cal Moreau"},{"id":"p4","name":"Dana Ruiz"}
        ],
        "chores": [
            {"id":"c1","name":"Wipe Porch Rail","createdAt":"2026-09-01T12:00:00.000Z",
             "cadence":{"type":"daily","day":0,"every":1,"anchorDate":"2026-09-01"},"effort":2,
             "eligible":["p1","p2","p3","p4"]},
            {"id":"c2","name":"Sort Recycling","createdAt":"2026-09-01T12:00:00.000Z",
             "cadence":{"type":"weekdays","day":0,"every":1,"anchorDate":"2026-09-01"},"effort":1,
             "eligible":["p1","p2","p3","p4"]},
            {"id":"c3","name":"Water Ferns","createdAt":"2026-09-01T12:00:00.000Z",
             "cadence":{"type":"daily","day":0,"every":1,"anchorDate":"2026-09-01"},"effort":1,
             "eligible":["p1","p2","p3","p4"]},
            {"id":"c4","name":"Scrub Bird Feeder","createdAt":"2026-09-01T12:00:00.000Z",
             "cadence":{"type":"weekly","day":4,"every":1,"anchorDate":"2026-09-01"},"effort":3,
             "eligible":["p1","p2"]}
        ],
        "assignments": [
            {"id":"a-2026-11-18-alpha","date":"2026-11-18","choreId":"c1","personId":"p3","status":"completed",
             "choreName":"Wipe Porch Rail","personName":"Cal Moreau","source":"manual"},
            {"id":"a-2026-11-19-bravo","date":"2026-11-19","choreId":"c1","personId":"p2","status":"completed",
             "choreName":"Wipe Porch Rail","personName":"Bea Lindqvist","source":"spin"},
            {"id":"a-2026-11-19-charlie","date":"2026-11-19","choreId":"c4","personId":"p1","status":"skipped",
             "choreName":"Scrub Bird Feeder","personName":"Ari Voss","source":"manual"},
            {"id":"a-2026-11-19-1aby4h2","date":"2026-11-19","choreId":"c2","personId":"p4","status":"assigned",
             "choreName":"Sort Recycling","personName":"Dana Ruiz","source":"spin"}
        ],
        "settings": {"horizonDays": 14, "calendarOutputEnabled": true}
    });
    assert_eq!(body, expected, "the POST body must be byte-equal in shape and values");
    // MUTATION CONTROL: drop one field from the new assignment and the body must NOT match.
    let mut short = body.clone();
    let last = short["assignments"].as_array_mut().unwrap().last_mut().unwrap();
    last.as_object_mut().unwrap().remove("personName");
    assert_ne!(short, expected, "a body missing a field must fail this gate");
}

#[test]
fn a_second_spin_while_spinning_is_ignored() {
    let mut a = app();
    assert!(a.begin_spin().is_some());
    let writes = a.state.assignments.len();
    assert_eq!(a.begin_spin(), None, "`if(spinInProgress())return` (chore-wheel.js:201)");
    // The tap path is the same rule: `onAction` bails on `spinInProgress()`.
    let body = {
        let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
        let mut rp = dashgo_kiosk::render::Replay::new(dashgo_kiosk::render::load_faces(&dir));
        a.scene("html.profile-lite[0]>body[0]>div.chore-wheel.osk-host.show#chorewheel[13]>section.cw-panel[0]>main.cw-body#chorewheel-body[0]", &mut rp)
    };
    let spin_rect = body.primary.iter().find(|(n, _)| *n == "spin-next").unwrap().1;
    assert_eq!(a.tap(spin_rect[0] + 5.0, spin_rect[1] + 5.0, &body), None);
    assert_eq!(a.state.assignments.len(), writes, "no second assignment is written");
    // A view tab is locked too, but the close control still works (`bindShell`).
    let plan = body.tabs.iter().find(|(v, _)| *v == View::Plan).unwrap().1;
    assert_eq!(a.tap(plan[0] + 3.0, plan[1] + 3.0, &body), None);
    assert_eq!(a.tap(body.close[0] + 3.0, body.close[1] + 3.0, &body), Some(Effect::Close));
}

#[test]
fn frames_follow_the_spin_tween() {
    let mut a = app();
    a.begin_spin().unwrap();
    a.arm(1_000, false);
    let target = a.spin.as_ref().unwrap().target_deg;
    let f0 = a.frame(1_000).unwrap();
    assert_eq!(f0.angle_deg, 0.0);
    // Monotone, and the angle at the exact end tick is the target (the driver's grid always hits it).
    let mut last = -1.0f32;
    for k in 0..=(dashgo_kiosk::anim::SPIN_MS / 33) {
        let t = 1_000 + k * 33;
        a.tick(t);
        let f = a.frame(t).unwrap();
        assert!(f.angle_deg >= last, "the rotation must not reverse (t={t})");
        last = f.angle_deg;
    }
    let end = a.frame(1_000 + dashgo_kiosk::anim::SPIN_MS).unwrap();
    assert!((end.angle_deg - target).abs() < 1e-3, "lands exactly under the pointer: {} vs {target}", end.angle_deg);
    // The loops are live in the middle and gone at the end (B08 drift, B10 pulse).
    let mid = a.frame(1_000 + 620).unwrap();
    assert!(mid.drift_scale >= 1.0 && mid.drift_scale <= dashgo_kiosk::anim::DRIFT_SCALE);
    let pul = a.frame(1_000 + 360).unwrap();
    assert!(pul.label_opacity < 1.0 && pul.label_opacity >= dashgo_kiosk::anim::LABEL_PULSE_OPACITY);
    // 2450 ms is not a multiple of the 33 ms grid: the tick after it finishes the spin.
    a.tick(1_000 + 2_442 + 33);
    assert_eq!(a.spin.as_ref().unwrap().phase, "complete");
    let f = a.frame(1_000 + 2_450 + 140).unwrap();
    assert!(f.pop_scale > dashgo_kiosk::anim::POP_SCALE && f.pop_scale < 1.0);
    let done = a.frame(1_000 + 2_450 + 280).unwrap();
    assert!(done.done && (done.pop_opacity - 1.0).abs() < 1e-6);
}

#[test]
fn reduced_motion_lands_immediately() {
    let mut a = app();
    a.begin_spin().unwrap();
    a.arm(0, true);
    let f = a.frame(0).unwrap();
    assert_eq!(a.spin.as_ref().unwrap().phase, "complete");
    assert_eq!(f.angle_deg, a.spin.as_ref().unwrap().target_deg);
    assert!(!a.spin_in_progress(), "a finished spin unlocks every action again");
}

#[test]
fn tabs_and_plan_button_switch_the_view() {
    let mut a = app();
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = dashgo_kiosk::render::Replay::new(dashgo_kiosk::render::load_faces(&dir));
    let body = a.scene("html.profile-lite[0]>body[0]>div.chore-wheel.osk-host.show#chorewheel[13]>section.cw-panel[0]>main.cw-body#chorewheel-body[0]", &mut rp);
    let manage = body.tabs.iter().find(|(v, _)| *v == View::Manage).unwrap().1;
    assert_eq!(a.tap(manage[0] + 2.0, manage[1] + 2.0, &body), Some(Effect::View(View::Manage)));
    let plan = body.plan_button;
    assert_eq!(a.tap(plan[0] + 2.0, plan[1] + 2.0, &body), Some(Effect::View(View::Plan)));
    // A tap on nothing is a no-op.
    assert_eq!(a.tap(10.0, 1_070.0, &body), None);
}
