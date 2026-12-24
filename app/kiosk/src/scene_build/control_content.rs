//! F22i — the Dashboard Control MESSAGES page (`#ctrlpage-content`), sections 1-3 and 6 in this
//! module and 4, 5, 7, 8 in `control_content_dates.rs` / `control_content_feed.rs`.
//!
//! Eight `details.ctrlsec[data-lazy]` cards in `app/index.html:114-121` order. The page is
//! `data-accordion` + `data-lazy`, so 1.5.26 opens ONE card at a time and each body is rendered on
//! its first `toggle` only (`control-lazy-loader.js`), which is why a card that has never been
//! opened paints no body rows at all. The frame is `control_overview::section` (the shared card).
//!
//! Bodies are quoted per section in `kiosk/apps/control_content.rs`; a card's children sit in its
//! `div#<host>` and are 12 px apart (`message-forms.css:202`).
use serde_json::Value;

use crate::kiosk::apps::control_content::Card;
use crate::kiosk::apps::control_content_form::Form;
/// One card's payloads + editor state, borrowed for the paint.
pub struct ContentModel<'a> {
    pub cards: &'a [Card; 8],
    pub search: &'a crate::kiosk::textfield::TextField,
    pub form: Option<&'a Form>,
    pub builtins: &'a [Value],
    pub drawer: bool,
    pub providers_open: bool,
    pub removed: &'a [String],
    pub cleared: bool,
    /// FX67-1: the focus test's live hold on the keyboard, if any.
    pub osk: Option<crate::scene_build::control_set::OskField>,
}
