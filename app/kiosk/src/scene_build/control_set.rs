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
    pub search: &'a str,
    /// The Control PIN being set, changed or removed.
    pub pin: Option<&'a crate::kiosk::apps::control_pages::control_sec_acts::PinForm>,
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
