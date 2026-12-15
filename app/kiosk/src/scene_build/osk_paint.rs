//! F25-5 — the on-screen keyboard's PAINT cascade, from the active theme's ink.
//!
//! Split out of `scene_build::osk` (size guard + "new code in new files"). The cascade is the one
//! `scene_build::osk`'s module docs tabulate, with every `var()` resolved through
//! [`OskInk`](crate::visual::theme_ink::OskInk) instead of the `basic` literals:
//!
//! | element | winner |
//! |---|---|
//! | `#osk` | `control/theme-weather.css:52-55` `background:var(--ctrl-fill);border-color:var(--ctrl-line)` over `control/messages-osk.css:35-42` (1 px top border, top corners at `--ctrl-radius-md`, the `0 -10px 22px rgba(0,0,0,.24)` up-shadow) |
//! | `.oskkey` | `dashboard/control-overlay.css:79-83` literal cap `rgba(255,255,255,.08)` + `border:1px solid var(--line)`, with `control/messages-osk.css:46-49` re-declaring `border-color:var(--ctrl-line)` and `--ctrl-radius-sm` |
//! | `.oskkey.osksubmit` | `control/messages-osk.css:169` `border-color:var(--accent);background:var(--ctrl-accent-bg);color:var(--fg)` |
//! | `.oskkey.on` | `control/consistency.css:9-19` `background:var(--ctrl-accent-bg);border-color:var(--ctrl-accent-border)` |
//!
//! The two radii are geometry, not colour (`control/tokens.css:18-19`), so they stay here.
use crate::visual::styles::{FontStyle, Outline, PaintStyle};
use crate::visual::theme_ink::OskInk;

/// `--ctrl-radius-sm` (`control/tokens.css:18`).
pub(crate) const RADIUS_KEY: f64 = 10.0;
/// `--ctrl-radius-md` (`:19`).
pub(crate) const RADIUS_PANEL: f64 = 14.0;

/// A style with no paint of its own: the base every cap starts from.
pub(crate) fn bare(tag: &str, classes: &[&str], family: &str, size: f64, color: &str) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: tag.to_string(),
        classes: classes.iter().map(|c| c.to_string()).collect(),
        background_color: "rgba(0, 0, 0, 0)".into(),
        background_image: String::new(),
        color: color.to_string(),
        opacity: 1.0,
        border_width: [0.0; 4],
        border_style: std::array::from_fn(|_| "none".into()),
        border_color: std::array::from_fn(|_| color.to_string()),
        border_radius: [0.0; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: FontStyle {
            family: family.to_string(),
            size,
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

/// `border:1px solid <color>` on all four sides.
pub(crate) fn border_1px(mut s: PaintStyle, color: &str) -> PaintStyle {
    s.border_width = [1.0; 4];
    s.border_style = std::array::from_fn(|_| "solid".into());
    s.border_color = std::array::from_fn(|_| color.to_string());
    s
}

/// The `#osk` panel: 1 px top border, rounded top corners, the theme fill over a 22 px up-shadow
/// (`messages-osk.css:35-42` + `theme-weather.css:52-55`).
pub(crate) fn panel_style(family: &str, ink: &OskInk) -> PaintStyle {
    let mut s = bare("div", &["show"], family, 16.0, &ink.fg);
    s.background_color = ink.fill.clone();
    s.border_width = [1.0, 0.0, 0.0, 0.0];
    s.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
    s.border_color = std::array::from_fn(|_| ink.line.clone());
    s.border_radius = [RADIUS_PANEL, RADIUS_PANEL, 0.0, 0.0];
    s.box_shadow = crate::visual::theme_ink::PANEL_SHADOW.into();
    s.padding = [12.0, 14.0, 12.0, 14.0];
    s
}

/// One cap: `.oskkey` with the state variants `.osksubmit` and `.on` (see the module table).
pub(crate) fn key_style(family: &str, size: f64, wide: bool, submit: bool, on: bool, ink: &OskInk) -> PaintStyle {
    let mut cls: Vec<&str> = vec!["oskkey"];
    if wide {
        cls.push("wide");
    }
    if on {
        cls.push("on");
    }
    if submit {
        cls.push("osksubmit");
    }
    let mut s = border_1px(bare("button", &cls, family, size, &ink.fg), &ink.key_line);
    s.background_color = ink.key_bg.clone();
    s.border_radius = [RADIUS_KEY; 4];
    if submit {
        s.background_color = ink.accent_bg.clone();
        s.border_color = std::array::from_fn(|_| ink.accent.clone());
    } else if on {
        s.background_color = ink.accent_bg.clone();
        s.border_color = std::array::from_fn(|_| ink.accent_border.clone());
    }
    s
}
