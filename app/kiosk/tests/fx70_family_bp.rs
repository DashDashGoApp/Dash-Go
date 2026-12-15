//! F23-5 gate — the Family Message Board's `@media(max-width:760px)` branch
//! (`app/ui/family-board.css:16,23,26`):
//! * the shared card panel goes full-bleed at 98vh with an 18 px radius (`appshell::build_themed`);
//! * a note row becomes one column with its actions on a stretched second row;
//! * an inbox card stacks its action full width.
//!
//! `lists.css` has NO 760 px rule (its panel changes at 640), so `#listsapp` must keep the 94vh
//! clamp at 760 — that negative is asserted here too, because a shared panel rule is exactly where
//! a breakpoint leaks onto a surface that does not own it.
//!
//! Mutations run by hand (each must fail this file):
//! * `family_narrow::BREAK` 760 -> 759: the note-row and inbox-card assertions at 760 fail
//!   (run; both FAILED). The panel half is pinned by literal 760/761 on `appshell`'s own branch.
use std::cell::RefCell;

use dashgo_kiosk::kiosk::apps;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::appshell::{self, AppShellSpec};
use dashgo_kiosk::scene_build::family_narrow::{self, BREAK};

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as geom_prefs)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn spec(id: &'static str) -> AppShellSpec<'static> {
    let app = apps::by_id(id).unwrap_or_else(|| panic!("{id} is registered"));
    AppShellSpec {
        id: app.root_id,
        root_classes: app.root_classes,
        root_idx: app.root_idx,
        panel_tag: app.panel_tag,
        panel_class: app.panel_class,
        head_tag: app.head_tag,
        head_class: app.head_class,
        close_tag: app.close_tag,
        close_classes: app.close_classes,
        close_id: app.close_id,
        body_tag: app.body_tag,
        body_class: app.body_class,
        title_id: app.title_id,
        status_id: app.status_id,
        title: app.shell_title,
        status: None,
        tabs_h: 0.0,
        body_line: None,
        tier: app.tier,
    }
}

#[test]
fn panel_is_full_bleed_at_760() {
    let rp = replay();
    let mut rp = rp.borrow_mut();
    let s = spec("family-board");

    // 761: the unfixed card — `min(820px, 94vh)` centred in the 2vw padding.
    let above = appshell::build(&s, (761.0, 600.0), "balanced", &mut rp);
    assert!((above.panel[3] - 564.0).abs() < 0.01, "761 keeps the 94vh clamp, got {}", above.panel[3]);

    // 760: `width:100%;height:98vh;max-height:98vh` — the padding box is the width, 0.98vh the height.
    let at = appshell::build(&s, (760.0, 600.0), "balanced", &mut rp);
    let pad = 0.02 * 760.0;
    assert!((at.panel[0] - pad).abs() < 0.01, "full-bleed panel starts at the 2vw padding");
    assert!((at.panel[2] - (760.0 - 2.0 * pad)).abs() < 0.01, "width:100% of the padded root");
    assert!((at.panel[3] - 588.0).abs() < 0.01, "98vh of 600, got {}", at.panel[3]);
    assert!((at.panel[1] - 6.0).abs() < 0.01, "a 98vh panel stays centred (2 x 0.01vh)");
}

#[test]
fn lists_keeps_its_own_panel_below_760() {
    let rp = replay();
    let mut rp = rp.borrow_mut();
    let s = spec("todo");
    let at = appshell::build(&s, (760.0, 600.0), "balanced", &mut rp);
    assert!((at.panel[3] - 564.0).abs() < 0.01, "lists.css has no 760 rule: 94vh, got {}", at.panel[3]);
}

#[test]
fn note_row_stacks_below_760() {
    assert_eq!(BREAK, 760.0, "`@media(max-width:760px)`");
    let acts = [96.0, 74.0, 104.0]; // synthetic label widths: Edit / Archive / Delete
    let wide = family_narrow::note_row(761.0, 700.0, 63.0, &acts);
    assert!(!wide.stacked);
    assert_eq!(wide.h, 2.0 + 28.0 + 63.0, "one grid row, padding 14 + 1px border");
    assert!(wide.main_w < 700.0 - 28.0, "the text column stops short of the action column");

    let at = family_narrow::note_row(760.0, 700.0, 63.0, &acts);
    assert!(at.stacked, "`max-width:760px` is inclusive");
    assert!((at.main_w - (700.0 - 2.0 - 28.0)).abs() < 0.01, "the text takes the whole content box");
    assert!((at.h - (2.0 + 28.0 + 63.0 + 12.0 + 48.0)).abs() < 0.01, "text row + 12 gap + 48 action row");
    // `flex:1` shares: three buttons and two 8 px gaps across the content box.
    let content = 700.0 - 2.0 - 28.0;
    assert!((at.act_w_each - (content - 16.0) / 3.0).abs() < 0.01);
    // The action row starts under the text block, not beside it.
    assert!(at.act_dy >= 1.0 + 14.0 + 63.0);
}

#[test]
fn inbox_card_stacks_below_760() {
    assert_eq!(BREAK, 760.0, "`@media(max-width:760px)`");
    let wide = family_narrow::inbox_card(761.0, 700.0, 120.0);
    assert!(!wide.stacked);
    assert!((wide.act_w - 120.0).abs() < 0.01, "above 760 the label decides the width");
    assert!((wide.h - (28.0 + 45.0)).abs() < 0.01);

    let at = family_narrow::inbox_card(760.0, 700.0, 120.0);
    assert!(at.stacked);
    assert!((at.act_w - (700.0 - 2.0 - 28.0)).abs() < 0.01, "inbox action goes full width (width:100%)");
    assert!((at.h - (28.0 + 45.0 + 12.0 + 48.0)).abs() < 0.01);
}
