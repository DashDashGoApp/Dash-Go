//! F22g — the Dashboard Control console's CALENDARS page (`#ctrlpage-calendars`).
//!
//! Six `details.ctrlsec[data-lazy]` cards in `app/index.html:105-112`'s order: Manage calendars
//! (`data-default-open`), Calendar layout/density & text, Moon, Calendar source health, Event cache,
//! Household Schedules. The page is `data-accordion` + `data-lazy`, so 1.5.26 keeps ONE card open and
//! builds a body on its first `toggle` only (`control-lazy-loader.js`); a card that never opened
//! paints an EMPTY host, which is what the `controlcals` capture shows for cards 1-5.
//!
//! The card frame is `control_overview::section` (measure-then-paint, 76 px summary, `[open]`
//! 1 px border + 8 px gap); section 1's body is `scene_build/control_calmanager.rs`, whose group
//! cards live in `control_calprivate.rs`. Sections 2-6 are NOT built yet — their bodies are empty
//! (the chunk doc's status records what remains).
use crate::render::scene::Item;

use super::control::{ControlSpec, Painter};
use super::control_overview::{body_rail, page_root, section};
use super::keys::seg;
use super::{Builder, Rect};

/// One Calendars card: its summary label (`app/index.html:106-111`) and `data-lazy` value.
pub(crate) struct Sec {
    pub title: &'static str,
    pub lazy: &'static str,
}

/// The six cards, in document order (the `details.ctrlsec[i]` owner index).
pub(crate) const SECTIONS: [Sec; 6] = [
    Sec { title: "Manage calendars", lazy: "cals" },
    Sec { title: "Calendar layout, density & text", lazy: "calendarlayout" },
    Sec { title: "Moon", lazy: "moon" },
    Sec { title: "Calendar source health", lazy: "calhealth" },
    Sec { title: "Event cache", lazy: "cache" },
    Sec { title: "Household Schedules", lazy: "schedules" },
];

/// The Calendars page. `cursor` is the ABSOLUTE content y (`page[1] + 12 - scroll`).
pub(crate) fn calendars(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    let root = page_root(root, "calendars");
    let (bx, bw) = body_rail(page);
    let mut y = *cursor;
    for (i, sec) in SECTIONS.iter().enumerate() {
        let key = format!("{root}>{}", seg("details", &["ctrlsec"], None, i));
        let open = spec.cal_open == Some(i);
        let tag = format!("calendars:{i}");
        y = section(p, sec.title, &key, &tag, page, y, open, spec.profile, |p, top| body(p, spec, i, &key, bx, bw, top)) + 12.0;
    }
    *cursor = y;
    y
}

/// One card's body height. `data-lazy`: only the open card has a body at all.
fn body(p: &mut Painter, spec: &ControlSpec, idx: usize, key: &str, bx: f64, bw: f64, top: f64) -> f64 {
    if spec.cal_open != Some(idx) {
        return 0.0;
    }
    match idx {
        0 => super::control_calmanager::body(p, spec, key, bx, bw, top),
        1 => super::control_callayout::body(p, spec, key, bx, bw, top),
        2 => super::control_calcards::moon(p, spec, key, bx, bw, top),
        4 => super::control_calcards::cache(p, spec, key, bx, bw, top),
        3 => super::control_calhealth::body(p, spec, key, bx, bw, top),
        5 => super::control_calsched::body(p, spec, key, bx, bw, top),
        // Every card 0-5 is built; an unknown index paints nothing.
        _ => 0.0,
    }
}

/// Unused-import guard for the builder type the remaining bodies will use.
#[allow(dead_code)]
fn _unused(_b: &Builder, _i: &Item) {}
