//! F22j — the Settings page (`#ctrlpage-control`): `div.ctrlstack#ctrlstack-control` with a
//! `.ctrlcardrow.ctrlcardrow-control-secondary` holding the Security/PIN and Location cards, then
//! People and Lists.
//!
//! DOM (`app/index.html:120-131`), in document order: the card row is the stack's child [0] (the
//! Security card `[0]` and Location `[1]` are ITS children), `details.ctrlsec.ctrlsec-people[1]`
//! and `details.ctrlsec.ctrlsec-todo[2]`.
//!
//! OT6/D52: the Performance-profile card (`details.ctrlsec-profile`, the stack's old child 0) is
//! GONE — 1.5.26's profile picker set a preset the kiosk no longer has a tier for, and every one of
//! the six settings it wrote keeps its own Control editor. The witnesses for this page
//! (`controlset{sec,loc,people,todo}*`) were re-captured with that card hidden
//! (`DASHGO_SCENE_CSS='details.ctrlsec-profile{display:none!important}'`), a documented deliberate
//! delta between the shipped 1.5.26 page and the kiosk's own.
//!
//! Layout, quoted: `#ctrl .ctrlstack{display:flex;flex-direction:column;gap:12px}` with
//! `.ctrlstack>.ctrlsec{margin:0}` (`layout.css:102-110`); `.ctrlcardrow{display:grid;
//! grid-template-columns:minmax(0,1fr);gap:12px}` and, at `@media (min-width:1280px)`,
//! `#ctrlpage-control .ctrlcardrow-control-secondary{grid-template-columns:repeat(2,minmax(0,1fr));
//! align-items:start}` (`layout.css:152-157`).
use serde_json::Value;

use super::control::{ControlSpec, Painter};
use super::control_overview::{body_rail, page_root, section};
use super::keys::seg;
use super::Rect;

/// The live OSK's field (`showOSKFor`'s target): the focused `input.oskfield`'s hit tag, its live
/// value and the caret's char offset. F22m: the field paints this instead of its placeholder, so a
/// cap press is visible on the page (the keyboard panel itself is appended by `control_route`).
pub struct OskField {
    pub tag: String,
    pub text: String,
    pub caret: usize,
}

/// Everything the Settings page paints: the four lazy models plus the page's own open/confirm state.
/// ONE field on [`ControlSpec`] (`settings_page`) so a union merge stays cheap.
pub struct SettingsView<'a> {
    pub open: Option<usize>,
    pub security: Option<&'a Value>,
    pub location: Option<&'a Value>,
    pub geo: Option<&'a Value>,
    pub people: Option<&'a Value>,
    pub todo: Option<&'a Value>,
    /// The armed confirm (`set:sec:…` — the PIN form's own two-tap).
    pub armed: Option<&'a str>,
    /// `(kind, person id)` while a people row shows its confirm card.
    pub confirm: Option<(&'a str, &'a str)>,
    /// FX66-1: `CTRL_PEOPLE_STATE.editing` — the row showing `peopleRenameForm`.
    pub rename: Option<&'a crate::kiosk::apps::control_pages::control_people_acts::RenameForm>,
    /// FX66-2: `CTRL_PEOPLE_STATE.pinEditing` — the row showing `peopleInboxPINForm` (and, while it
    /// is up, the fixed numeric keypad it opens).
    pub pin_form: Option<&'a crate::kiosk::apps::control_pages::control_people_acts::PinForm>,
    /// True while the location editor replaces the saved-location card.
    pub loc_editing: bool,
    /// The live keyboard's field while a Settings field has focus (`None` = no field focused).
    pub osk: Option<&'a OskField>,
    /// FX59: `SettingsState::owed` — the cards whose first read is still out, `1 << i`.
    pub owed: u8,
}

impl SettingsView<'_> {
    pub fn is_open(&self, i: usize) -> bool {
        self.open == Some(i)
    }

    /// FX59: card `i`'s body is still owed to a request in flight (the pre-answer window).
    pub fn is_owed(&self, i: usize) -> bool {
        self.owed & (1 << i) != 0
    }
}

/// The card titles, in document order.
pub(crate) const TITLES: [&str; 4] = [
    "Security / PIN",
    "Location",
    "People",
    "Lists / optional Microsoft To Do",
];
/// The card classes that carry a page-local rule.
const CLASSES: [&str; 4] = ["ctrlsec-security", "", "ctrlsec-people", "ctrlsec-todo"];

/// The page. `cursor` is the absolute content y (`page[1] + 12 - scroll`).
pub(crate) fn control_page(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    let root = page_root(root, "control");
    let stack = format!("{root}>{}", seg("div", &["ctrlstack"], Some("ctrlstack-control"), 0));
    let sv = spec.settings_page;
    let mut y = *cursor - 12.0;

    // The first child is the secondary row (Security/PIN + Location) — `layout.css:152-157` — and it
    // starts at the page's own first offset (`*cursor - 12`), exactly where the retired profile card
    // used to start.
    let row = format!("{stack}>{}", seg("div", &["ctrlcardrow", "ctrlcardrow-control-secondary"], None, 0));
    // The reference STACKS the two cards at 1920x1080 (`controlsetprofile`: security [263,709,1394,102],
    // location [263,823,1394,102] — full width, 12 px apart), so the `@media (min-width:1280px)`
    // two-track rule (`layout.css:152-157`) is not the winning declaration in the frozen bundle. The
    // port follows the capture, not the rule.
    if false {
        let col = (page[2] - 12.0) / 2.0;
        let a = [page[0], 0.0, col, 0.0];
        let b = [page[0] + col + 12.0, 0.0, col, 0.0];
        let top = y;
        let h1 = card(p, spec, sv, 1, &row, 0, a, top) - top;
        let h2 = card(p, spec, sv, 2, &row, 1, b, top) - top;
        y = top + h1.max(h2);
    } else {
        for (n, i) in [0usize, 1].into_iter().enumerate() {
            y = card(p, spec, sv, i, &row, n, page, y);
            y += 12.0;
        }
        y -= 12.0;
    }

    // 2 — People, 3 — Lists, full width.
    for (n, i) in [2usize, 3].into_iter().enumerate() {
        y += 12.0;
        y = card(p, spec, sv, i, &stack, n + 1, page, y);
    }
    *cursor = y;
    y
}

/// One `details.ctrlsec`: its frame, its `data-lazy` body and the `sec:<i>` hit row.
fn card(p: &mut Painter, spec: &ControlSpec, sv: Option<&SettingsView<'_>>, i: usize, parent: &str, idx: usize, page: Rect, y: f64) -> f64 {
    let classes: Vec<&str> = if CLASSES[i].is_empty() { vec!["ctrlsec"] } else { vec!["ctrlsec", CLASSES[i]] };
    // The owner index is the element's position among its PARENT's children: the stack holds
    // profile[0], the card row[0], people[1], todo[2]; the row holds security[0], location[1].
    let key = format!("{parent}>{}", seg("details", &classes, None, idx));
    let open = sv.is_some_and(|s| s.is_open(i));
    // `data-lazy`: a card's body exists once its FIRST open built it. 1.5.26 keeps a built body
    // laid out (clipped and inert) after the card closes again, but it PAINTS nothing then —
    // FX26d (`control_overview::section`): a closed card never runs its body closure. This flag
    // therefore only decides whether an OPEN card has a body yet (a card whose first open is still
    // loading paints its frame and no rows, `control-lazy-loader.js`).
    let loaded = sv.is_some_and(|s| match i {
        0 => s.security.is_some(),
        1 => s.location.is_some(),
        2 => s.people.is_some(),
        _ => s.todo.is_some(),
    });
    let tag = format!("{i}");
    let (bx, bw) = rail(page);
    let body_key = format!("{key}>{}", seg("div", &["ctrlsecbody"], None, 0));
    let host = match i {
        0 => Some(seg("div", &[], Some("ctrlsecurity"), 0)),
        // `renderCtrlLocation` adds `locpanel` to the ROW itself (`control-location-lock.js:18`):
        // the card host IS `div.ctrlrow.locpanel#ctrlloc`, not a wrapper around it.
        1 => Some(seg("div", &["ctrlrow", "locpanel"], Some("ctrlloc"), 0)),
        2 => Some(seg("div", &[], Some("ctrlpeople"), 0)),
        _ => Some(seg("div", &[], Some("ctrltodo"), 0)),
    };
    let host_key = format!("{body_key}>{}", host.unwrap_or_default());
    section(p, TITLES[i], &key, &tag, page, y, open, spec.profile, |p, top| {
        if !loaded {
            // FX59: 1.5.26 is never empty between the press and the answer — the card's own
            // synchronous paint (`renderCtrlLocation`) or its loading state card is in the DOM
            // before any request leaves (`control_set_pending`).
            if sv.is_some_and(|s| s.is_owed(i)) {
                return super::control_set_pending::body(p, spec, sv, i, &host_key, bx, bw, top);
            }
            return 0.0;
        }
        let sv = spec.settings_page;
        match i {
            0 => super::control_set_sec::body(p, sv.and_then(|s| s.security), sv.and_then(|s| s.armed), &host_key, bx, bw, top),
            1 => super::control_set_loc::body(p, sv.and_then(|s| s.location), sv.and_then(|s| s.geo), sv.is_some_and(|s| s.loc_editing), sv.and_then(|s| s.osk), &host_key, bx, bw, top),
            2 => super::control_set_people::body(p, sv.and_then(|s| s.people), sv.and_then(|s| s.confirm), sv.and_then(|s| s.rename), sv.and_then(|s| s.pin_form), sv.and_then(|s| s.osk), &host_key, bx, bw, top),
            _ => super::control_set_todo::body(p, sv.and_then(|s| s.todo), sv.and_then(|s| s.osk), &host_key, bx, bw, top),
        }
    })
}

/// The card body's `div#<id>` rail: `min(100%,1190px)` centred in the body's own padding.
fn rail(page: Rect) -> (f64, f64) {
    body_rail(page)
}
