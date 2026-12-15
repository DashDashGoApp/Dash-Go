//! The Control console's SIX PAGES as one registry: every page owns its taps, its lazy reads and its
//! painter entry in its own module, and `apps/control.rs` (plus `scene_build/control.rs`'s
//! `page_content`) dispatches through [`PAGES`] only.
//!
//! HOW TO ADD A PAGE OR A CARD:
//! 1. a page = one module here, one `PAGES` row (its `Tab`, `tap`, `paint`), and (if it paints a real
//!    body) one `scene_build/control_<page>.rs` painter it forwards to;
//! 2. a card inside a page = a `sec_build/control_disp_*`-style module plus a match arm INSIDE that
//!    page's `tap`/`paint` — never in `apps/control.rs`, and never in a shared file both pages edit.
//! Keep `apps/control.rs` shell-only: the PIN gate, the tab rail, the idle timer and close.

pub(crate) mod calendars;
// F22k: the Calendars page's Quick-visibility popup writes (`cv:*`).
pub(crate) mod calvis_acts;
pub(crate) mod content;
pub(crate) mod control;
// FX50: the console's request lane and its adopt table (every loopback call off the frame thread).
pub(crate) mod ctl_adopt;
pub(crate) mod ctl_lane;
// F22j-b: the live OSK seam for this page's three text fields (`control_osk`).
pub(crate) mod control_osk;
// FX66-1/FX66-2: the People card's rename + inbox-PIN forms and their numeric keypad.
pub mod control_people_acts;
// F22m: the Lists card's local writes (`set:todo:*`).
pub(crate) mod control_todo_acts;
// F22n: the Household Schedules rule editor's state, taps and save (`hscEditRule`).
pub(crate) mod hsc_edit;
// F27: the Security card's PIN form writes and `Lock now` (`set:sec:*`).
pub(crate) mod control_sec_acts;
pub(crate) mod display;
pub(crate) mod overview;
pub(crate) mod system;
// F22m: the System page's update-progress poll (`runCtrlUpdatePoll`).
pub(crate) mod system_poll;
// FX40: the update-progress poll's request lane (the GET runs off the frame step).
pub(crate) mod system_poll_lane;

use super::control::{Act, Control, Tab};
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::Rect;

/// A page's press router: `None` = the tag belongs to another page (or to the shell).
pub(crate) type TapFn = fn(&mut Control, &str, i64) -> Option<Act>;
/// A page's painter entry: the body cursor returned for the next page (`cursor += …`).
pub(crate) type PaintFn = fn(&mut Painter, &ControlSpec, Rect, &mut f64, &str) -> f64;

/// One console page.
pub(crate) struct Page {
    pub tab: Tab,
    pub tap: TapFn,
    pub paint: PaintFn,
}

/// The six pages in `#ctrl`'s tab order (`control-navigation.js:190`).
pub(crate) const PAGES: [Page; 6] = [
    Page { tab: Tab::Overview, tap: overview::tap, paint: overview::paint },
    Page { tab: Tab::Display, tap: display::tap, paint: display::paint },
    Page { tab: Tab::Calendars, tap: calendars::tap, paint: calendars::paint },
    Page { tab: Tab::Content, tap: content::tap, paint: content::paint },
    // The sixth page is `control` in `index.html` (slug `control`) but `Tab::Settings` in the model.
    Page { tab: Tab::Settings, tap: control::tap, paint: control::paint },
    Page { tab: Tab::System, tap: system::tap, paint: system::paint },
];

/// The page that owns `tab` (the painter's dispatch).
pub(crate) fn page_for(tab: Tab) -> &'static Page {
    PAGES.iter().find(|p| p.tab == tab).unwrap_or(&PAGES[0])
}

/// A tab switch's page-owned first-show work (the shell's tab arm calls this once): the Calendars
/// page opens its `data-default-open` card and runs that card's lazy read.
pub(crate) fn on_switch(c: &mut Control, tab: Tab) {
    if tab == Tab::Calendars {
        calendars::default_open(c);
    }
}

/// Route one press through the pages. The shell's own tags are handled by `Control::tap` BEFORE
/// this call, so a page never sees them.
///
/// F22m — the SHOWING page is tried FIRST: in 1.5.26 every control lives inside its own
/// `#ctrlpage-<slug>` subtree and its listeners are page-scoped, so a tag can only belong to the
/// page on screen. The flat tag vocabulary makes that invisible until two pages pick the same
/// prefix: the Messages page claims every `osk:*` tag (`control_content.rs:228-258`), which ate the
/// Settings page's keyboard BEFORE this rule (the seam's caps were dead on the device). The other
/// pages still get a turn afterwards — several tags (`sec:<n>`, `tg:<id>`) are page-generic and are
/// claimed by whichever card is showing.
pub(crate) fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Act> {
    let cur = c.tab;
    if let Some(a) = PAGES.iter().find(|p| p.tab == cur).and_then(|p| (p.tap)(c, tag, now_ms)) {
        return Some(a);
    }
    PAGES.iter().filter(|p| p.tab != cur).find_map(|p| (p.tap)(c, tag, now_ms))
}
