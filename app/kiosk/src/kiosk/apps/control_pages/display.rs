//! Control page: DISPLAY — the six `data-lazy` cards. Live-half taps for sections 1-3
//! (`control_display::tap`, F22d) and 4-6 (`Control::display_tap`, F22e), each card's first-open
//! read, and the painter entry (`scene_build/control_display.rs`). Moved out of `apps/control.rs`
//! (hotspot split), so a later Display chunk only adds code here and in its own `control_disp_*`.

use super::super::control::{Act, Control};
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::Rect;

/// One press on the Display page. `None` = not this page's tag.
pub(crate) fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Act> {
    let act = match tag {
            // The Display page IS `data-accordion` (`index.html:99`): opening a card closes the one
            // that was open (the lazy loader then drops the closed body, `control-lazy-loader.js`).
            // The toggle + the settings/themes read is F22d's `control_display::tap`; the card's own
            // read (weather / maps) is F22e's `load_display_card`, landed by the same first open.
            t if t.starts_with("sec:display:") => {
                let (act, msg) = crate::kiosk::apps::control_display::tap(c, t);
                if let Some(i) = c.display_open {
                    c.load_display_card(i);
                }
                if let Some(m) = msg {
                    c.msg = m;
                }
                act
            }
            // Sections 1-3's controls (`theme:*`, `vis:*`, `typ:*`).
            t if t.starts_with("theme:") || t.starts_with("vis:") || t.starts_with("typ:") => {
                let (act, msg) = crate::kiosk::apps::control_display::tap(c, t);
                if let Some(m) = msg {
                    c.msg = m;
                }
                act
            }
            // F22e: the Display cards' writes/reads (`control_display_acts.rs`).
            t if t.starts_with("wx:") || t.starts_with("map:") || t.starts_with("scr:") => c.display_tap(t, now_ms),
        _ => return None,
    };
    Some(act)
}

/// The page body (`#ctrlpage-display`), painted by `scene_build/control_display.rs`.
pub(crate) fn paint(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    crate::scene_build::control_display::display(p, spec, page, cursor, root)
}
