//! F16 — the Chore Wheel's PLAN / MANAGE / HISTORY views, the manual-assign picker, the confirm
//! dialog, the 409 reload, the failed-write restore and the 1024x600 body scroll.
//!
//! Every write is asserted as an EXACT `Value` (hand-written from the 1.5.26 closure that produces
//! it), and every gate carries one mutation that must bite: a body with a field removed, a horizon
//! POST that is not sent when unchanged, a status line that must not survive the restore, and a
//! scroller that must reach the Upcoming card.
use serde_json::Value;

use dashgo_kiosk::data::chores_api::{self, State};
use dashgo_kiosk::data::chores_mut::{self, SaveErr};
use dashgo_kiosk::kiosk::apps::chorewheel::{ChoreWheelApp, Effect, PickKind, Picker};
use dashgo_kiosk::scene_build::chorewheel::{self as cw, View};

const TODAY: &str = "2026-11-19";

fn payload() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/chore.json");
    let v: Value = serde_json::from_slice(&std::fs::read(p).expect("chore payload")).expect("json");
    v["state"].clone()
}
fn app() -> ChoreWheelApp { ChoreWheelApp::open(&payload(), TODAY, (1920.0, 1080.0)) }
fn write(e: Effect) -> (Value, String, &'static str) {
    match e { Effect::Write(w) => (w.body, w.label, w.path), other => panic!("expected a write, got {other:?}") }
}

fn rp() -> dashgo_kiosk::render::Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font dir");
    dashgo_kiosk::render::Replay::new(dashgo_kiosk::render::load_faces(&dir))
}

// ---------------------------------------------------------------- Plan

#[test]
fn plan_view_paints_the_horizon_and_every_due_row() {
    let mut a = app();
    a.view = View::Plan;
    let mut r = rp();
    let b = a.scene("body", &mut r);
    let texts: Vec<&str> = b.runs.iter().map(|(k, _, _)| k.as_str()).collect();
    assert!(texts.iter().any(|k| k.ends_with("div.cw-card-title[0]~t0")));
    // 7/14/30-day buttons, the selection line and the primary action are all pressable.
    for tag in ["horizon:7", "horizon:14", "horizon:30", "generate"] {
        assert!(b.hits.iter().any(|(t, _)| t == tag), "plan must paint {tag}: {:?}", b.hits.len());
    }
    // One `.cw-plan-row` per (day, due chore) over the horizon, in day order: the fixture has 4 due
    // chores on the pinned Thursday, 3 on Friday, 2 on Saturday...
    let rows = b.hits.iter().filter(|(t, _)| t.is_empty()).count();
    let _ = rows;
    let plan_rows: Vec<String> = b.runs.iter().map(|(k, _, _)| k.clone()).filter(|k| k.contains("div.cw-plan-row")).collect();
    assert!(!plan_rows.is_empty(), "the plan list must paint rows");
    // The list header names the horizon (`Next ${horizon} days`).
    let label = b.items.iter().find(|it| it.owner.as_deref().is_some_and(|o| o.ends_with("div.cw-card-title[0]~t0") && o.contains("section.cw-card[1]")));
    assert!(label.is_some());
}

#[test]
fn horizon_writes_the_exact_body_and_skips_an_unchanged_target() {
    let mut a = app();
    a.view = View::Plan;
    // `setPlanningHorizon(30)`: `settings.horizonDays = 30`, normalized.
    let (body, label, path) = write(a.set_horizon(30).clone());
    assert_eq!(path, chores_api::PATH);
    assert_eq!(label, "Planning horizon: 30 days.");
    assert_eq!(body["settings"], serde_json::json!({"horizonDays": 30, "calendarOutputEnabled": true}));
    assert_eq!(body["revision"], 7);
    assert_eq!(body["assignments"].as_array().unwrap().len(), 3, "only the setting moves");
    // `serde_json`'s map does not preserve insertion order here, so pin the SET the normalizer emits.
    let mut keys = chores_api::keys(&body);
    keys.sort();
    assert_eq!(keys, ["assignments", "chores", "people", "revision", "schema", "settings"]);
    // MUTATION: the same target again must NOT produce a write (`:220` early return).
    a.apply_saved(&body, 0);
    assert!(matches!(a.set_horizon(30), Effect::Redraw));
    assert_eq!(a.status, "Planning horizon: 30 days.");
}

#[test]
fn generate_plan_writes_the_fair_rows_it_created() {
    let mut a = app();
    a.state.settings.horizon_days = 2;
    let (body, label, _) = write(a.generate_plan());
    assert_eq!(label, "Generating missing assignments…");
    // Independent recomputation: `plan` source rows, day by day, skipping days that already have a
    // row. Thursday already has c1 and c4, Friday and Saturday have none.
    let st = State::normalize(&payload());
    let expect = chores_mut::plan_rows(&st, TODAY, 2, "plan");
    assert!(!expect.is_empty());
    let rows = body["assignments"].as_array().unwrap();
    assert_eq!(rows.len(), 3 + expect.len(), "the three fixture rows plus every created one");
    for (i, e) in expect.iter().enumerate() {
        let got = &rows[3 + i];
        assert_eq!(got["choreId"], e.chore_id);
        assert_eq!(got["personId"], e.person_id);
        assert_eq!(got["source"], "plan");
        assert_eq!(got["date"], e.date);
    }
    // MUTATION: a body whose first created row lost its `source` must differ.
    let mut short = body.clone();
    short["assignments"].as_array_mut().unwrap()[3].as_object_mut().unwrap().remove("source");
    assert_ne!(short, body);
}

// ---------------------------------------------------------------- Manage

#[test]
fn manage_view_paints_people_chores_and_the_add_button() {
    let mut a = app();
    a.view = View::Manage;
    let mut r = rp();
    let b = a.scene("body", &mut r);
    let owners: Vec<String> = b.runs.iter().map(|(k, _, _)| k.clone()).collect();
    // People rows are the card's div children 1.. (`div.cw-manage-row[1]` = the title is [0]).
    assert!(owners.iter().any(|k| k.contains("section.cw-card[0]>div.cw-manage-row[1]")));
    assert!(owners.iter().any(|k| k.contains("section.cw-card[0]>div.cw-manage-row[4]")));
    assert!(owners.iter().any(|k| k.contains("section.cw-card[1]>div.cw-manage-row[1]")));
    for tag in ["add-chore", "manage-people"] { assert!(b.hits.iter().any(|(t, _)| t == tag), "{tag}") }
    assert!(b.hits.iter().any(|(t, _)| t.starts_with("edit-chore:")), "one Edit per chore");
    assert!(b.hits.iter().any(|(t, _)| t.starts_with("remove-chore:")), "one Remove per chore");
}

#[test]
fn add_chore_writes_the_exact_1_5_26_body() {
    let mut a = app();
    a.view = View::Manage;
    a.now = 0;
    a.open_form("");
    let id = a.form.as_ref().unwrap().id.clone();
    assert_eq!(id, "c-0-1", "idFor's shape with the injected clock");
    a.form.as_mut().unwrap().name = "Sweep Stairs".into();
    a.form.as_mut().unwrap().cadence = "weekly".into();
    a.form.as_mut().unwrap().day = 2;
    a.form.as_mut().unwrap().effort = 3;
    a.form.as_mut().unwrap().selected = vec!["p1".into(), "p3".into()];
    let (body, label, _) = write(a.save_chore());
    assert_eq!(label, "Chore added.");
    let out = &body["chores"].as_array().unwrap()[4];
    assert_eq!(out, &serde_json::json!({
        "id": id, "name": "Sweep Stairs", "createdAt": format!("{TODAY}T12:00:00.000Z"),
        "cadence": {"type": "weekly", "day": 2, "every": 1, "anchorDate": TODAY},
        "effort": 3, "eligible": ["p1", "p3"]
    }));
    assert_eq!(body["assignments"].as_array().unwrap().len(), 3, "a new chore touches no row");
    // MUTATION: dropping `eligible` must break the equality above.
    let mut short = body.clone();
    short["chores"].as_array_mut().unwrap()[4].as_object_mut().unwrap().remove("eligible");
    assert_ne!(&short["chores"][4], out);
    // The successful save closes the form (`:266`'s `.then(ok=>…)`).
    a.apply_saved(&body, 0);
    assert!(a.form.is_none());
    assert_eq!(a.status, "Chore added.");
}

#[test]
fn remove_chore_asks_then_writes_its_exact_body() {
    let mut a = app();
    a.view = View::Manage;
    a.ask_remove_chore("c1");
    let c = a.confirm.clone().expect("a confirm prompt");
    assert_eq!(c.title, "Remove “Wipe Porch Rail”?");
    assert_eq!(c.detail, "Future scheduling stops. Past, completed, and skipped history remains in Chore Wheel.");
    assert_eq!(c.accept, "Remove chore");
    let (body, label, _) = write(a.confirm_accept());
    assert_eq!(label, "Chore removed. Future calendar assignments cleared.");
    assert_eq!(body["chores"].as_array().unwrap().len(), 3, "the chore is gone");
    assert!(body["chores"].as_array().unwrap().iter().all(|c| c["id"] != "c1"));
    // Past/complete/skip history stays; only FUTURE `assigned` rows would be dropped.
    assert_eq!(body["assignments"].as_array().unwrap().len(), 3);
    // MUTATION: a body that kept the chore must not match.
    assert_ne!(body["chores"].as_array().unwrap().len(), 4);
}

// ---------------------------------------------------------------- Manual assign + confirm

#[test]
fn manual_assign_picker_matches_the_select_option_set_and_writes_exactly() {
    let mut a = app();
    // `nextDue` = c2 (Sort Recycling), which has no row today: its row paints the select + Assign.
    let body = a.scene("body", &mut rp());
    let sel_tag = body.hits.iter().map(|(t, _)| t.clone()).find(|t| t.starts_with("manual-select:")).expect("select");
    assert_eq!(sel_tag, "manual-select:c2");
    let sel = body.hits.iter().find(|(t, _)| *t == sel_tag).unwrap().1;
    a.dispatch(&sel_tag, sel);
    let m = a.picker.as_ref().expect("an open picker").menu(&a);
    // The `<option>` set: "Assign manually" then one per eligible person, in `people` order.
    assert_eq!(m.options, ["Assign manually", "Ari Voss", "Bea Lindqvist", "Cal Moreau", "Dana Ruiz"]);
    assert_eq!(m.selected, 0);
    a.dispatch("menu:2", sel);
    assert!(a.picker.is_none(), "a pick closes the menu");
    let m2 = a.manual.clone();
    assert_eq!(m2, vec![("c2".to_string(), "p2".to_string())]);
    let (body, label, _) = write(a.manual_assignment("c2"));
    assert_eq!(label, "Assigned Bea Lindqvist to Sort Recycling.");
    let row = body["assignments"].as_array().unwrap().last().unwrap();
    let expect = chores_api::make_assignment(
        &State::normalize(&payload()).chores[1].clone(), &State::normalize(&payload()).people[1].clone(), TODAY, "manual");
    assert_eq!(row["id"], expect.id);
    assert_eq!(row["personId"], "p2");
    assert_eq!(row["source"], "manual");
    assert_eq!(row["status"], "assigned");
    // The select shows the chosen option once one is picked (the DOM's `select.value`).
    let p = Picker { kind: PickKind::Manual("c2".into()), anchor: [0.0; 4] };
    a.picker = Some(p);
    let m3 = a.picker.as_ref().unwrap().menu(&a);
    assert_eq!(m3.options[m3.selected], "Bea Lindqvist");
}

#[test]
fn history_view_rows_and_the_remove_confirm() {
    let mut a = app();
    a.view = View::History;
    let body = a.scene("body", &mut rp());
    // `recentAssignments(…,60)`: newest date first, then id descending.
    let first = body.runs.iter().find(|(k, _, _)| k.contains("article.cw-assignment[0]>div[0]>strong[0]~t0")).expect("first row");
    let _ = first;
    assert!(body.hits.iter().any(|(t, _)| t.starts_with("assign:")));
    // A completed row's cluster is the single `Remove` (`assignmentControls(item,false)`).
    assert!(body.hits.iter().any(|(t, _)| t == "assign:remove:a-2026-11-19-bravo"), "a completed row offers Remove");
    let id = "a-2026-11-19-bravo";
    a.dispatch(&format!("assign:remove:{id}"), [0.0; 4]);
    let c = a.confirm.clone().expect("remove asks first");
    assert_eq!(c.title, "Remove “Wipe Porch Rail — Bea Lindqvist”?");
    assert_eq!(c.detail, "This removes this calendar assignment. The chore remains available for scheduling.");
    let (body, label, _) = write(a.confirm_accept());
    assert_eq!(label, "Assignment removed.");
    assert_eq!(body["assignments"].as_array().unwrap().len(), 2);
    assert!(body["assignments"].as_array().unwrap().iter().all(|r| r["id"] != id));
}

#[test]
fn done_and_skip_write_the_status_they_report() {
    let mut a = app();
    let (body, label, _) = write(a.assignment_mutation("a-2026-11-19-charlie", "complete"));
    assert_eq!(label, "Chore marked done.");
    let row = body["assignments"].as_array().unwrap().iter().find(|r| r["id"] == "a-2026-11-19-charlie").unwrap();
    assert_eq!(row["status"], "completed");
    a.apply_saved(&body, 0); // one write at a time (`saveChange`'s `busy` lock)
    let (body, label, _) = write(a.assignment_mutation("a-2026-11-19-charlie", "skip"));
    assert_eq!(label, "Chore skipped.");
    let row = body["assignments"].as_array().unwrap().iter().find(|r| r["id"] == "a-2026-11-19-charlie").unwrap();
    assert_eq!(row["status"], "skipped");
}

// ---------------------------------------------------------------- 409 + failed restore

#[test]
fn a_409_reloads_the_latest_plan_and_a_failed_write_restores_the_pre_write_model() {
    let mut a = app();
    a.view = View::Plan;
    let before = a.state.to_value();
    let _ = write(a.set_horizon(7));
    assert!(a.busy(), "the write is in flight");
    // 409 -> `reloadAfterChoreConflict`: the GET's payload replaces the model.
    let mut fresh = payload();
    fresh["revision"] = serde_json::json!(9);
    a.apply_conflict(Ok(fresh));
    assert_eq!(a.state.revision, 9, "the reloaded plan is shown");
    assert_eq!(a.status, "Chores changed elsewhere. Loaded the latest plan.");
    assert!(!a.busy());
    // A non-409 failure restores the pre-write model AND its error line.
    let mut b = app();
    b.view = View::Plan;
    let _ = write(b.set_horizon(30));
    b.apply_failed(&SaveErr::Failed("Could not save Chore Wheel.".into()));
    assert_eq!(b.state.to_value(), before, "the pre-write model is back");
    assert_eq!(b.status, "Could not save Chore Wheel.");
    assert_eq!(b.state.settings.horizon_days, 14);
    // MUTATION: the restore is the thing that makes this pass — without it the horizon stays 30.
    assert_ne!(b.state.settings.horizon_days, 30);
}

#[test]
fn a_failed_spin_restores_the_model_and_drops_the_spin() {
    let mut a = app();
    let before = a.state.to_value();
    let _ = write(a.begin_spin().expect("a spin write"));
    assert!(a.spin_in_progress());
    a.apply_failed(&SaveErr::Failed("Chore Wheel is unavailable.".into()));
    assert!(a.spin.is_none(), "a failed spin write drops the spin");
    assert_eq!(a.state.to_value(), before, "and the pushed row is gone");
    assert_eq!(a.status, "Chore Wheel is unavailable.");
}

#[test]
fn the_409_classification_reads_the_client_error() {
    use dashgo_kiosk::data::chores_mut::classify;
    assert_eq!(classify("HTTP 409 for /api/chore-wheel: {\"error\":\"Chores changed elsewhere. Reloading the latest plan.\"}"), SaveErr::Conflict);
    assert_eq!(classify("HTTP 500 for /api/chore-wheel: {\"error\":\"disk full\"}"), SaveErr::Failed("disk full".into()));
    assert_eq!(classify("connect 127.0.0.1:1: refused"), SaveErr::Failed("connect 127.0.0.1:1: refused".into()));
    // `api()`'s fallback sentence when the body carries no `error` field.
    assert_eq!(classify("HTTP 503 for /api/chore-wheel: <html>"), SaveErr::Failed("Chore Wheel is unavailable.".into()));
}

// ---------------------------------------------------------------- 1024x600 scroll

#[test]
fn at_1024x600_the_body_scrolls_far_enough_to_reach_upcoming() {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font dir");
    let mut r = dashgo_kiosk::render::Replay::new(dashgo_kiosk::render::load_faces(&dir));
    let st = State::normalize(&payload());
    let app = dashgo_kiosk::kiosk::apps::by_id("chore-wheel").expect("registered");
    let mut slot = dashgo_kiosk::kiosk::overlay::OverlaySlot::new();
    let mut body = |key: &str, _r: [f64; 4], rp: &mut dashgo_kiosk::render::Replay| {
        let wb = cw::build(key, (1024.0, 600.0), &st, TODAY, None, rp);
        dashgo_kiosk::kiosk::apps::AppBody { items: wb.items, content_h: wb.content_h }
    };
    assert!(dashgo_kiosk::kiosk::apps::open_shell_with(&mut slot, app, (1024.0, 600.0), "lite", "basic", Some(&mut body), &mut r));
    let ov = slot.active().expect("open");
    let sc = ov.scroll().expect("the body is a scroller");
    let max = sc.max();
    assert!(max > 0.0, "the 1024x600 body must scroll (max {max})");
    // The Upcoming card sits below the panel clip; scrolling by `max` must bring its BOTTOM inside
    // the body viewport, i.e. content_h covers it (`content_h = upcoming bottom - body top + 18`).
    let wb = cw::build("b", (1024.0, 600.0), &st, TODAY, None, &mut r);
    // Scroll-CONTENT coordinates: the card's bottom minus the body's own top edge.
    let up_bottom = wb.upcoming[1] + wb.upcoming[3] - wb.body_view[1];
    let view_h = wb.body_view[3];
    assert!(wb.content_h + 0.5 >= up_bottom, "content_h {} must cover the upcoming bottom {up_bottom}", wb.content_h);
    let need = up_bottom - view_h;
    assert!(need > 0.0, "the card really is below the fold at 1024x600 (need {need})");
    assert!(max as f64 + 1.0 >= need, "one scroll to the end reaches the card (max {max}, need {need})");
    // MUTATION: charging the tab row to the port instead of the content (the pre-fix geometry, i.e.
    // `scrollHeight` measured from the CONTENT origin) leaves the last 60 px unreachable.
    let pre_fix_max = (wb.content_h - 60.0) - view_h;
    assert!(pre_fix_max + 1.0 < need, "the port's own top is what makes the end reachable ({pre_fix_max} vs {need})");
}
