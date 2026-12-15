//! F9-visibility — the whole surface, end to end: the demo app mounted through the F8 shell, a tap
//! on a field opening the keyboard ABOVE it, taps on the painted caps editing that field, and the
//! focused field staying visible above the panel.
//!
//! Nothing here reaches into layout maths to decide where a key is: every tap is aimed at the
//! centre of a cap the LAST BUILT FRAME actually painted (`host.geom`), which is the same object
//! `key_at` hits — so a build that stopped painting a key would fail here, not silently pass.
use std::cell::RefCell;

use dashgo_kiosk::kiosk::osk_host::{OskHost, TapOut};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::appshell::Tier;

const VP: (f64, f64) = (1280.0, 800.0);

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

fn host() -> OskHost { OskHost::demo(VP, "full") }

fn owner_has(items: &[std::sync::Arc<dashgo_kiosk::render::scene::Item>], needle: &str) -> usize {
    items.iter().filter(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle))).count()
}

/// The centre of the cap whose CURRENT label is `label` (the frame's own geometry).
fn cap(host: &OskHost, label: &str) -> (f64, f64) {
    let g = host.geom.as_ref().expect("keyboard open");
    let k = g
        .rows
        .iter()
        .flat_map(|r| r.keys.iter())
        .find(|k| k.label == label)
        .unwrap_or_else(|| panic!("no cap labelled {label:?} in this frame"));
    let (x, y, w, h) = (k.rect.x as f64 / 64.0, k.rect.y as f64 / 64.0, k.rect.w as f64 / 64.0, k.rect.h as f64 / 64.0);
    (x + w / 2.0, y + h / 2.0)
}

fn field_centre(host: &OskHost, i: usize) -> (f64, f64) {
    let r = host.field_box_screen(i);
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

#[test]
fn the_shell_paints_alone_until_a_field_is_focused() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    let items = h.frame(&mut rp);
    assert!(items.len() > 5);
    assert!(owner_has(&items, "section.osk-demo-panel") > 0, "the app shell's panel paints");
    assert!(owner_has(&items, "input.oskfield") > 0, "the demo's input paints");
    assert!(owner_has(&items, "textarea.oskfield") > 0, "the demo's textarea paints");
    assert_eq!(owner_has(&items, "div.show#osk["), 0, "no keyboard until a field is focused");
    assert!(!h.osk.is_open());
    assert_eq!(h.fields.len(), 2);
    assert_eq!(h.fields[1].len(), 0);
    assert!(h.fields[1].multiline, "the second demo field is a textarea");
}

#[test]
fn tapping_a_field_opens_the_keyboard_above_the_app_shell() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    h.frame(&mut rp);
    let (x, y) = field_centre(&h, 0);
    assert_eq!(h.tap(x, y, 1000, &mut rp), TapOut::Osk);
    assert!(h.osk.is_open());
    assert_eq!(h.osk.target, Some(0));

    let items = &h.items;
    assert!(owner_has(items, "div.show#osk[") > 0, "the keyboard paints");
    // PRECEDENCE: the keyboard's items come AFTER the app shell's, i.e. they paint on top
    // (`#osk{position:fixed;z-index:10020}`). The last item of the frame belongs to the keyboard.
    let last = items.last().unwrap().owner.as_deref().unwrap_or("");
    assert!(last.contains("div.show#osk["), "the keyboard is the last thing painted, got {last}");
    // …and the app is still there underneath (they coexist; the keyboard does not replace it).
    assert!(owner_has(items, "section.osk-demo-panel") > 0);
    assert!(owner_has(items, "oskdemo-title") > 0, "the shell's own title run is still painted");
    assert!(h.osk_top().unwrap() < VP.1, "the panel is docked at the bottom of the viewport");
    assert!(h.osk_top().unwrap() > VP.1 * 0.5);
}

#[test]
fn painted_caps_edit_the_focused_field() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    h.frame(&mut rp);
    let (fx, fy) = field_centre(&h, 0);
    h.tap(fx, fy, 1000, &mut rp);

    // Shift is latched on open, so the first cap types uppercase (K0 §2.4).
    let (ax, ay) = cap(&h, "A");
    assert_eq!(h.tap(ax, ay, 1100, &mut rp), TapOut::Edited);
    assert_eq!(h.fields[0].value(), "A");
    // The shift was consumed by the first key, so the caps read lowercase again.
    let (bx, by) = cap(&h, "b");
    h.tap(bx, by, 1200, &mut rp);
    assert_eq!(h.fields[0].value(), "Ab");
    let (sx, sy) = cap(&h, "space");
    h.tap(sx, sy, 1300, &mut rp);
    assert_eq!(h.fields[0].value(), "Ab ");
    let (kx, ky) = cap(&h, "⌫");
    h.tap(kx, ky, 1400, &mut rp);
    assert_eq!(h.fields[0].value(), "Ab");
    assert!(h.builds >= 5, "each edit rebuilt the body ({} builds)", h.builds);
}

#[test]
fn layer_switches_and_a_digit_pad_are_reachable_by_tap() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    h.frame(&mut rp);
    let (fx, fy) = field_centre(&h, 0);
    h.tap(fx, fy, 1000, &mut rp);
    let (sx, sy) = cap(&h, "?123");
    assert_eq!(h.tap(sx, sy, 1100, &mut rp), TapOut::Osk);
    assert_eq!(h.osk.layer, dashgo_kiosk::kiosk::osk_live::Layer::Symbols);
    let (ex, ey) = cap(&h, "!");
    h.tap(ex, ey, 1200, &mut rp);
    assert_eq!(h.fields[0].value(), "!");
    let (ax, ay) = cap(&h, "ABC");
    h.tap(ax, ay, 1300, &mut rp);
    assert_eq!(h.osk.layer, dashgo_kiosk::kiosk::osk_live::Layer::Letters);
    // The digit row is on the letters layer too (row 1), so a digit cap is a plain character.
    let (dx, dy) = cap(&h, "7");
    h.tap(dx, dy, 1400, &mut rp);
    assert_eq!(h.fields[0].value(), "!7");
}

#[test]
fn done_escape_and_an_outside_tap_all_close_the_keyboard() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    for (label, how) in [("hide", 0u8), ("Escape", 1), ("outside", 2)] {
        let mut h = host();
        h.frame(&mut rp);
        let (fx, fy) = field_centre(&h, 0);
        h.tap(fx, fy, 1000, &mut rp);
        assert!(h.osk.is_open());
        match how {
            0 => {
                let (dx, dy) = cap(&h, "hide");
                h.tap(dx, dy, 1100, &mut rp);
            }
            1 => assert!(h.escape(&mut rp), "Escape is the keyboard's first"),
            _ => {
                // The filler region of the body: inside the app, outside the keyboard.
                let r = h.body;
                h.tap(r[0] + r[2] / 2.0, r[1] + 180.0, 1100, &mut rp);
            }
        }
        assert!(!h.osk.is_open(), "{label} must close the keyboard");
        assert!(h.osk.target.is_none(), "{label}: the target is dropped with it (D25-F5)");
        assert_eq!(owner_has(&h.items, "div.show#osk["), 0, "{label}: nothing of it paints");
        assert!(owner_has(&h.items, "section.osk-demo-panel") > 0, "{label}: the app stays up");
    }
}

/// The keyboard covers the lower part of the viewport, so a field near the bottom of the body can
/// only be edited if the port scrolled it into the part the panel leaves visible — 1.5.26's
/// `scrollIntoView({block:"center"})` after a `--osk-h` host pad (`shared-osk.js:203-206`).
#[test]
fn the_focused_field_stays_visible_above_the_keyboard() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    h.frame(&mut rp);
    let before = h.field_box_screen(1);
    let port_bottom = h.body[1] + h.body[3];
    assert!(before[1] + before[3] > port_bottom, "the textarea starts below the fold (y {} vs port {port_bottom})", before[1]);

    // Tap the sliver of it that is on screen (the top of the field).
    h.tap(before[0] + 40.0, before[1] + 8.0, 1000, &mut rp);
    assert_eq!(h.osk.target, Some(1), "the textarea took the focus");
    assert!(h.scroll.offset > 0.0, "the port scrolled to make room ({})", h.scroll.offset);

    let after = h.field_box_screen(1);
    let top = h.osk_top().unwrap();
    assert!(after[1] >= h.body[1] - 0.5, "the field did not scroll out of the top: {after:?}");
    assert!(after[1] + after[3] <= top + 0.5, "the field's bottom ({}) clears the keyboard ({top})", after[1] + after[3]);
    // …and it is still reachable by a tap (the hit test agrees with what was painted).
    assert_eq!(h.field_at(after[0] + 40.0, after[1] + after[3] / 2.0), Some(1));
    // The content height gained the `--osk-h` pad, so the last field can be brought fully clear.
    assert!(h.scroll.content_h > h.base_content_h() as f32 + 250.0, "the host pad grew the scroll extent");
}

#[test]
fn a_tap_places_the_caret_and_typing_lands_there() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    h.fields[0].insert("hello world");
    h.fields[0].set_caret(0);
    h.frame(&mut rp);
    let r = h.field_box_screen(0);

    // Right of centre → a caret near the end of the value.
    h.tap(r[0] + r[2] * 0.9, r[1] + r[3] / 2.0, 1000, &mut rp);
    let right = h.fields[0].caret();
    assert!(right >= 10, "a tap near the right edge lands near the end, got {right}");
    // …and a tap on the text's left edge puts it at the start.
    h.tap(r[0] + 16.0, r[1] + r[3] / 2.0, 1100, &mut rp);
    assert_eq!(h.fields[0].caret(), 0, "a tap at the left edge is caret 0");
    assert_eq!(h.osk.target, Some(0), "tapping the same field keeps it focused");
}

#[test]
fn the_submit_key_fires_the_handlers_view_and_closes_first() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    h.frame(&mut rp);
    let (fx, fy) = field_centre(&h, 0);
    h.tap(fx, fy, 1000, &mut rp);
    // Only the first detail is shifted (the open latch); the rest are lowercase caps.
    for (i, ch) in ["T", "a", "s", "k"].iter().enumerate() {
        let (cx, cy) = cap(&h, ch);
        h.tap(cx, cy, 1100 + i as i64 * 100, &mut rp);
    }
    assert_eq!(h.fields[0].value(), "Task");
    let (sx, sy) = cap(&h, "Add"); // the field's own submit label
    assert_eq!(h.tap(sx, sy, 1600, &mut rp), TapOut::Submitted);
    assert_eq!(h.submits, vec![(0usize, "Task".to_string())]);
    assert!(!h.osk.is_open(), "submit hides the keyboard before the handler runs");
}

/// The textarea's own `↵` cap is a newline (D25-F1), and the field's submit label stays reachable
/// beside it.
#[test]
fn the_textarea_gets_a_newline_cap_and_keeps_its_submit_cap() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    let mut h = host();
    h.frame(&mut rp);
    let b = h.field_box_screen(1);
    h.tap(b[0] + 40.0, b[1] + 8.0, 1000, &mut rp);
    assert_eq!(h.osk.target, Some(1));
    let (nx, ny) = cap(&h, "↵");
    assert_eq!(h.tap(nx, ny, 1100, &mut rp), TapOut::Edited);
    assert_eq!(h.fields[1].value(), "\n");
    assert!(h.osk.is_open(), "a newline does not submit");
    let (sx, sy) = cap(&h, "Enter");
    assert_eq!(h.tap(sx, sy, 1200, &mut rp), TapOut::Submitted);
    assert_eq!(h.submits.len(), 1);
    // The demo shell is a Card tier, so the keyboard's panel is narrower than the viewport.
    assert_eq!(h.panel[2].min(VP.0), h.panel[2]);
    assert!(matches!(dashgo_kiosk::kiosk::apps::demo::DEMO.tier, Tier::Card));
}

#[test]
fn every_demo_field_is_reachable_and_the_demo_is_not_a_tile() {
    let ids: Vec<&str> = dashgo_kiosk::kiosk::apps::all().iter().map(|a| a.id).collect();
    assert!(!ids.contains(&"oskdemo"), "the demo host is not shipped as a launcher tile");
    assert!(dashgo_kiosk::kiosk::apps::by_id("oskdemo").is_none(), "the registry cannot resolve it");
    let mut h = host();
    for i in 0..2 {
        assert!(h.fields[i].placeholder.len() > 0);
    }
    // Field 1's box is genuinely below field 0's (the reveal case depends on it).
    let (a, b) = (dashgo_kiosk::kiosk::apps::demo::field_box([0.0, 0.0, 400.0, 600.0], 0), dashgo_kiosk::kiosk::apps::demo::field_box([0.0, 0.0, 400.0, 600.0], 1));
    assert!(b[1] > a[1] + a[3]);
    let _ = &mut h;
}
