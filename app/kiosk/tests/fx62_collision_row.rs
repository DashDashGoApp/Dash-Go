//! FX62-3 — the collided managed-schedule override replaces the RECURRING-RULE row by id (Q72).
//!
//! 1.5.26 (`app/ui/js/managed-schedules-popup.js`):
//! * `actions` — `div.managed-schedule-actions` — is appended 4th, right after the message
//!   (`:80-83`);
//! * the three custom actions (`Save chosen date` / `Skip this occurrence` / `Restore normal date`)
//!   live in a DIFFERENT row, `customActions`, appended LAST, after the date field, the subhead and
//!   the 4x2 shift grid (`:118-125`);
//! * on a collision 1.5.26 calls `actions.replaceChildren(Done, Edit recurring schedule)`
//!   (`:105-107`) — so the row that changes is the 4th one, NOT the last one, and the custom
//!   actions row survives untouched.
//!
//! A "replace the last block" implementation would delete Save/Skip/Restore and leave two
//! `Edit recurring schedule` rows. This file pins the by-id rule: the spec's 4th block is the
//! collision row, the LAST block is still the three custom actions, exactly one `ACT_EDIT` exists,
//! and the painted order is the DOM's.
//!
//! NOTE (recorded, not faked): at the FX62 base (`a026138`) `spec_with` ALREADY looked the row up by
//! id (FX57-8, `20500eb`), so there is no RED failure to quote here — a probe of the base printed
//! `block 3: Buttons cols=2 [(205,"Done"),(203,"Edit recurring schedule")]` with
//! `block 7: Buttons cols=3 [(200,"Save chosen date"),(201,"Skip this occurrence"),(202,"Restore
//! normal date")]`. What this file adds is the guard: the lookup is now named (`recurring_row`) and
//! matches ANY row carrying `ACT_EDIT`, and the assertions below fail the moment a positional
//! replacement comes back.
use std::path::PathBuf;

use serde_json::json;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::simplepop::{self, Block, Btn, Mode};
use dashgo_kiosk::scene_build::simplepop_dates::Day;
use dashgo_kiosk::scene_build::simplepop_managed as man;
use dashgo_kiosk::visual::styles::StyleTable;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn table() -> StyleTable { StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table") }

fn base() -> dashgo_kiosk::render::Scene {
    let bc = json!(["rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)"]);
    dashgo_kiosk::render::Scene::from_json(&json!({
        "bodyBg": "rgb(10, 10, 13)",
        "items": [{
            "k": "b", "owner": "html.profile-lite[0]>body[0]", "zp": [], "o": 0, "z": 0, "pos": 0, "op": 1,
            "clip": [0, 0, 1920, 1080], "r": [0, 0, 1920, 1080], "bg": "rgb(10, 10, 13)",
            "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"], "bc": bc, "rad": [0, 0, 0, 0]
        }]
    }))
}

fn info() -> man::Info {
    man::Info {
        kind: "schedule".into(),
        rule_id: "rule-sample".into(),
        nominal: Day::new(2026, 6, 8),
        actual: None,
        reason: String::new(),
    }
}

/// The ids of one block's buttons, `None` for a non-button block.
fn ids(b: &Block) -> Option<Vec<u16>> {
    match b {
        Block::Buttons { buttons, .. } => Some(buttons.iter().map(|b: &Btn| b.id).collect()),
        _ => None,
    }
}

#[test]
fn the_collision_row_is_built_by_id_not_by_position() {
    let s = man::spec_with("Household schedule", "Mon, Jun 8", &info(), "Saved.", true);
    assert_eq!(s.mode, Mode::Managed);
    // 1.5.26's DOM order: intro, detail, message, `actions`, date field, subhead, shifts, custom
    // actions (`:80-125`). The collision replaces block 3 — the `.managed-schedule-actions` row.
    assert_eq!(ids(&s.blocks[3]), Some(vec![man::ACT_DONE, man::ACT_EDIT]), "the 4th block is the collision row");
    // …and the LAST block is untouched: a positional replacement would have put Done here.
    let last = ids(s.blocks.last().expect("a body")).expect("the custom-actions row is a button row");
    assert_eq!(last, vec![man::ACT_SAVE, man::ACT_SKIP, man::ACT_RESTORE], "Save / Skip / Restore survive");
    // Exactly ONE recurring-rule route in the whole body (no duplicate `Edit recurring schedule`).
    let edits = s.blocks.iter().filter_map(ids).flatten().filter(|id| *id == man::ACT_EDIT).count();
    assert_eq!(edits, 1, "exactly one `Edit recurring schedule` (`:107`)");
    // The shift grid is still there.
    let shifts = s.blocks.iter().filter_map(ids).flatten().filter(|id| man::shift_of(*id).is_some()).count();
    assert_eq!(shifts, 8, "the 4x2 shift grid stays live");
}

#[test]
fn the_collided_panel_paints_done_above_the_custom_actions() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let (tb, b) = (table(), base());
    let s = man::spec_with("Household schedule", "Mon, Jun 8", &info(), "Saved.", true);
    let p = simplepop::build(&s, &tb, &b, &mut rp);
    let y = |id: u16| p.hits.iter().find(|(i, _)| *i == id).map(|(_, r)| r[1]).unwrap_or(f64::NAN);
    // DOM order on the glass: the collision row sits ABOVE the date field and the custom actions.
    assert!(y(man::ACT_DONE) < y(man::ACT_SAVE), "Done (`:106`) is above Save chosen date: {} vs {}", y(man::ACT_DONE), y(man::ACT_SAVE));
    assert!(y(man::ACT_EDIT) < y(man::ACT_SAVE), "Edit recurring schedule (`:107`) is above the custom actions");
    let x = |id: u16| p.hits.iter().find(|(i, _)| *i == id).map(|(_, r)| r[0]).unwrap_or(f64::NAN);
    assert!((y(man::ACT_SAVE) - y(man::ACT_SKIP)).abs() < 0.5 && (y(man::ACT_SKIP) - y(man::ACT_RESTORE)).abs() < 0.5,
        "Save / Skip / Restore stay on ONE `cols:3` row: {} {} {}", y(man::ACT_SAVE), y(man::ACT_SKIP), y(man::ACT_RESTORE));
    assert!(x(man::ACT_SAVE) < x(man::ACT_SKIP) && x(man::ACT_SKIP) < x(man::ACT_RESTORE), "…in `:118-122` order");
    // Every one of the six press targets is painted (the popup stays usable after a collision).
    for id in [man::ACT_DONE, man::ACT_EDIT, man::ACT_SAVE, man::ACT_SKIP, man::ACT_RESTORE] {
        assert!(p.hits.iter().any(|(i, _)| *i == id), "id {id} is painted");
    }
}
