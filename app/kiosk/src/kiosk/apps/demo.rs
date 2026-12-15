//! F9-demo — the TEST-ONLY app body: one single-line input and one `textarea`, inside the real F8
//! shell, so the live keyboard can be driven end to end without a household app.
//!
//! This is NOT a launcher tile: [`DEMO`] is a private [`App`] value that only this module and the
//! tests construct, and `apps::APPS` does not contain it, so `Universal app list`, the launcher
//! grid and `availableDashboardApps()` cannot reach it. It exists to prove the seam the shipping
//! apps will use: an app body declares fields, paints them with `textfield_paint`, hands their
//! CONTENT boxes to the host, and the host hands a tap on one of them to `osk_live`.
//!
//! The body is deliberately TALLER than its port and puts the textarea well below the fold
//! (`TEXTAREA_Y`), which is what makes "the focused field stays visible above the keyboard" a real
//! assertion instead of a no-op: on a 1280x800 viewport the panel's body port is ~600 px and the
//! keyboard's panel is ~300 px, so the textarea's content box can only clear the keyboard if the
//! host scrolled the port.
use std::sync::Arc;

use crate::kiosk::apps::App;
use crate::kiosk::textfield::{Mode, TextField};
use crate::kiosk::textfield_paint::{self, FieldLook};
use crate::render::scene::Item;
use crate::render::Replay;
use crate::scene_build::appshell::Tier;
use crate::scene_build::Builder;

/// Content-space geometry of the demo body (px, relative to the body port's top-left).
pub const INPUT_Y: f64 = 8.0;
pub const INPUT_H: f64 = 52.0;
pub const TEXTAREA_Y: f64 = 620.0;
pub const TEXTAREA_H: f64 = 120.0;
pub const CONTENT_H: f64 = 820.0;
/// The gap between the two fields, painted as a placeholder card region (a real body has rows).
const CARD_Y: f64 = 84.0;
const CARD_H: f64 = 404.0;

/// The demo app's shell identity: a Card-tier panel with the F8 shell's head/body/close, exactly
/// like a shipping app — only the id, the title and the body differ.
pub const DEMO: App = App {
    id: "oskdemo",
    order: 9_999, // unreachable by the launcher: never in `apps::APPS`
    title: "Keyboard test",
    description: "Test-only host for the native text field and keyboard.",
    launch: "openOskDemo()",
    shell_title: "Keyboard test",
    tier: Tier::Card,
    root_id: "oskdemo",
    root_classes: &["osk-app", "osk-host", "show"],
    root_idx: 19,
    panel_tag: "section",
    panel_class: "osk-demo-panel",
    head_tag: "header",
    head_class: "osk-demo-head",
    close_tag: "button",
    close_classes: &["osk-demo-close"],
    close_id: "oskdemo-close",
    body_tag: "main",
    body_class: "osk-demo-body",
    title_id: "oskdemo-title",
    status_id: None,
};

/// The two demo fields, in tap order.
pub fn fields() -> Vec<TextField> {
    vec![
        TextField::new("Task name", "", Mode::Text).maxlen(120).submit_label("Add"),
        TextField::new("Notes — one step per line", "", Mode::Text).multiline(true).maxlen(280),
    ]
}

/// One demo body: its items, its content height and the CONTENT-space box of every field.
pub struct DemoBody {
    pub items: Vec<Arc<Item>>,
    pub content_h: f64,
    pub boxes: Vec<[f64; 4]>,
}

/// The content box of field `i` in a body port at `rect` (content coords, pre-scroll).
pub fn field_box(rect: [f64; 4], i: usize) -> [f64; 4] {
    let (y, h) = if i == 0 { (INPUT_Y, INPUT_H) } else { (TEXTAREA_Y, TEXTAREA_H) };
    [rect[0] + 0.0, rect[1] + y, rect[2].max(120.0), h]
}

/// Paint the demo body under `key` (the shell's body owner key).
pub fn body(key: &str, rect: [f64; 4], fields: &[TextField], rp: &mut Replay) -> DemoBody {
    let (sans, _) = crate::render::fontpresets::preset_stacks("default");
    let look = FieldLook::new(sans);
    let mut b = Builder::new(rect[0] + rect[2], rect[1] + rect[3]);
    b.push_clip(rect);
    // The filler region: a plain panel where a real body would paint its rows. It exists so the
    // textarea sits below the fold of a Card-tier port.
    let card = [rect[0], rect[1] + CARD_Y, rect[2], CARD_H];
    let mut st = field_style_background();
    st.border_radius = [14.0; 4];
    b.push_box(card, &st, &format!("{key}>div.osk-demo-filler[0]"));

    let mut boxes = Vec::new();
    for (i, f) in fields.iter().enumerate() {
        let r = field_box(rect, i);
        let owner = format!("{key}>{}", if f.multiline { "textarea.oskfield[0]" } else { "input.oskfield[0]" });
        textfield_paint::paint(&mut b, r, f, &look, &owner, rp);
        boxes.push(r);
    }
    b.pop_clip();
    DemoBody { items: b.into_items(), content_h: CONTENT_H, boxes }
}

fn field_style_background() -> crate::visual::styles::PaintStyle {
    use crate::visual::styles::{FontStyle, Outline, PaintStyle};
    PaintStyle {
        sig: String::new(),
        tag: "div".into(),
        classes: vec!["osk-demo-filler".into()],
        background_color: "rgba(255, 255, 255, 0.045)".into(), // --card
        background_image: String::new(),
        color: "rgb(232, 232, 234)".into(),
        opacity: 1.0,
        border_width: [1.0; 4],
        border_style: std::array::from_fn(|_| "solid".into()),
        border_color: [(); 4].map(|_| "rgb(67, 69, 79)".to_string()),
        border_radius: [14.0; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: FontStyle {
            family: "Libre Franklin".into(),
            size: 17.0,
            weight: "400".into(),
            style: "normal".into(),
            letter_spacing: 0.0,
            line_height: "normal".into(),
            text_transform: "none".into(),
            text_align: "start".into(),
            white_space: "normal".into(),
            text_overflow: "clip".into(),
        },
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// The demo field's mode, exposed so a test can build the same field a shipping app would.
pub fn demo_mode() -> Mode { Mode::Text }
