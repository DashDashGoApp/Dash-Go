//! FX67-1 — the Messages page's LIVE OSK seam: every `oskInput` field on `#ctrlpage-content`
//! driven by the SAME machinery the rest of the console uses (`kiosk::osk_live` +
//! `kiosk::textfield` + the `#osk` panel `control_route_osk::append_osk` appends), not the
//! dead in-panel keyboard painter that used to sit in `scene_build::control_content_osk`.
//!
//! ## What 1.5.26 does
//! `oskInput(placeholder, value, opts)` (`control-content-osk.js:90-100`) builds `input.oskfield`
//! with `dataset.oskMode` (or the placeholder's own `yyyy-mm-dd` / `mm-dd` / `hh:mm` inference) and
//! binds `focus`/`click` to `showOSKFor(i)`; `oskSetSubmit(input, label, fn)`
//! (`shared-osk.js:70-81`) binds the keyboard's enter to the page's own button, so Enter runs the
//! same click the painted button would. Every field on this page sets both, so the inventory is:
//!
//! | card | field(s) | mode | submit |
//! |---|---|---|---|
//! | 0 personal | `search…` | text | `Done` → `drawList()` (re-filter) |
//! | 0 editor | `message text`, `date MM-DD (…)` | text, mmdd | `Add`/`Save` → save button |
//! | 1 temporary | `temporary message text` | text | `Add` → add button |
//! | 2 scheduled | `scheduled message text`, `start date YYYY-MM-DD`, `start time HH:MM`, `end time HH:MM`, `optional end date YYYY-MM-DD` | text, date, time, time, date | `Add`/`Save` → save button |
//! | 3 birthdays | `name`, `MM-DD` | text, mmdd | `Add`/`Save` → save button |
//! | 4 celebrations | `celebration label`, `MM-DD or YYYY-MM-DD` | text, mmdd/date | `Add`/`Save` → save button |
//! | 6 pulled items | `feed item text` | text | `Save` → save button |
//!
//! (`renderCtrlSources`/7 has no `oskInput`; the Screen-settings time editor in
//! `control-navigation.js:69` is the Display page's, not this page's.)
//!
//! ## This seam
//! One [`Seam`] per console holds the live keyboard (`OskLive`) and the ONE field it edits —
//! [`Target::Search`] (the page-level search input, `ContentState::search`) or
//! [`Target::Field(i)`] (field `i` of the open [`Form`](super::control_content_form::Form)). The
//! caps arrive as `osk:key:<token>` hits the console paints (`control_route_osk::append_osk`), the
//! field itself as `msg:search` / `msg:focus:<i>`, and the keyboard's own background as
//! `osk:panel`.
use crate::kiosk::osk_live::{Edit, OskLive};

/// The keyboard's target: the page's search input, or field `i` of the open editor form.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Search,
    Field(usize),
}

impl Target {
    /// The hit tag the FIELD paints (`oskInput`'s `focus`/`click` seam).
    pub fn hit_tag(self) -> String {
        match self {
            Target::Search => "msg:search".into(),
            Target::Field(i) => format!("msg:focus:{i}"),
        }
    }

    /// Parse a field's hit tag back into a target.
    pub fn of_tag(tag: &str) -> Option<Target> {
        if tag == "msg:search" {
            return Some(Target::Search);
        }
        tag.strip_prefix("msg:focus:").and_then(|i| i.parse().ok()).map(Target::Field)
    }
}

/// The live keyboard + the field it is editing.
#[derive(Default)]
pub struct Seam {
    pub osk: OskLive,
    pub target: Option<Target>,
}

impl Seam {
    pub fn new() -> Seam {
        Seam::default()
    }

    /// `showOSKFor(field)`: bind the keyboard to `t` and seed it from that field's CURRENT value
    /// (an `editor(c)` opens on the row's text, `control-content-osk.js:156-160`).
    pub fn focus(&mut self, t: Target, field: &mut crate::kiosk::textfield::TextField, now_ms: i64) {
        let idx = match t {
            Target::Search => 0,
            Target::Field(i) => i + 1,
        };
        self.osk.open_for(idx, field, now_ms);
        self.target = Some(t);
    }

    /// One cap (`osk_live::token_of`'s grammar).
    pub fn key(&mut self, token: &str, field: &mut crate::kiosk::textfield::TextField, now_ms: i64) -> Edit {
        if self.target.is_none() {
            return Edit::Idle;
        }
        self.osk.press(token, field, now_ms)
    }

    /// `hideOSK()` — the target is cleared, the layer/shift state survives (1.5.26 keeps
    /// `_oskLayer`/`_oskShift` between opens; `OskLive::close` is that same one operation).
    pub fn hide(&mut self) {
        self.target = None;
        self.osk.close();
    }

    pub fn is_open(&self) -> bool {
        self.target.is_some() && self.osk.is_open()
    }

    /// The keyboard's row tree for the current state (what `build_osk_panel` paints).
    pub fn tree(&self) -> serde_json::Value {
        self.osk.tree()
    }

    /// `oskSubmit`'s first half: drop the target and hand back the field that was bound, so the
    /// page can run that field's own `oskSetSubmit` handler.
    pub fn submit(&mut self) -> Option<Target> {
        let t = self.target?;
        self.hide();
        Some(t)
    }
}

// ---------------------------------------------------------------------------------------------
// The page's own seam: `ContentState` owns the keyboard, so it owns the field lookup too.
// ---------------------------------------------------------------------------------------------
use crate::kiosk::apps::control::Control;

use super::control_content::ContentState;
use super::control_content_write::{bday_save, celeb_save, feed_save, save, sched_save, temp_add, Done};

impl ContentState {
    /// `showOSKFor(field)`: bind the keyboard to `t`, seeded with that field's CURRENT value. The
    /// previous field's `oskfocus` class comes off (`shared-osk.js:186-188`).
    pub(crate) fn focus_target(&mut self, t: Target, now_ms: i64) {
        let ContentState { osk, search, form, .. } = self;
        search.focused = matches!(t, Target::Search);
        if let Target::Search = t {
            osk.focus(t, search, now_ms);
            return;
        }
        if let Target::Field(i) = t
            && let Some(f) = form.as_mut().and_then(|f| f.fields.get_mut(i)) {
                osk.focus(t, f, now_ms);
            }
    }

    /// One cap press, applied to the field the keyboard is bound to (`OskLive::press`).
    pub(crate) fn key_target(&mut self, token: &str, now_ms: i64) -> Edit {
        let Some(t) = self.osk.target else { return Edit::Idle };
        let ContentState { osk, search, form, .. } = self;
        let f = match t {
            Target::Search => search,
            Target::Field(i) => match form.as_mut().and_then(|f| f.fields.get_mut(i)) {
                Some(f) => f,
                None => return Edit::Idle,
            },
        };
        osk.key(token, f, now_ms)
    }

    /// What the painter reads: the focused field's hit tag, its live value and the caret's char
    /// offset — `None` while no keyboard is up (so every unfocused field paints as it always did).
    pub fn osk_view(&self) -> Option<crate::scene_build::control_set::OskField> {
        let t = self.osk.target.filter(|_| self.osk.is_open())?;
        let (tag, f) = match t {
            Target::Search => ("msg:search".to_string(), &self.search),
            Target::Field(i) => (format!("msg:focus:{i}"), self.form.as_ref()?.fields.get(i)?),
        };
        Some(crate::scene_build::control_set::OskField { tag, text: f.value().to_string(), caret: f.caret() })
    }
}

/// The Messages page's `osk:*` presses: a cap edits the bound field, `osk:submit` runs that field's
/// own `oskSetSubmit` button, `osk:hide` is `hideOSK()`. `None` = not a keyboard tag.
pub(crate) fn on_tap(c: &mut Control, st: &mut ContentState, tag: &str, now_ms: i64) -> Option<Done> {
    if !tag.starts_with("osk:") {
        return None;
    }
    // The keyboard's own background is a no-op (the reference's `#osk` has no handler).
    if tag == "osk:panel" {
        return Some(Done::rebuild());
    }
    if let Some(token) = tag.strip_prefix("osk:key:") {
        let token = token.to_string();
        return Some(match st.key_target(&token, now_ms) {
            Edit::Submit => submit(c, st, now_ms),
            Edit::Hide => Done::rebuild(),
            _ => Done::rebuild(),
        });
    }
    if tag == "osk:submit" {
        return Some(submit(c, st, now_ms));
    }
    if tag == "osk:hide" {
        st.osk.hide();
        return Some(Done::rebuild());
    }
    None
}

/// `oskSubmit` (`shared-osk.js:70-81`): the keyboard hides FIRST, then the field's bound button
/// runs. The personal-messages search binds `Done` → `drawList()` (the list re-filters from the live
/// value, which the painter already reads); every editor field binds its card's save.
fn submit(c: &mut Control, st: &mut ContentState, now_ms: i64) -> Done {
    if st.osk.submit().is_none() {
        return Done::rebuild();
    }
    let Some(sec) = st.form.as_ref().map(|f| f.sec) else { return Done::rebuild() };
    let d = match sec {
        0 => save(c, st, now_ms),
        1 => temp_add(c, st),
        2 => sched_save(c, st),
        3 => bday_save(c, st),
        4 => celeb_save(c, st),
        6 => feed_save(c, st),
        _ => Done::rebuild(),
    };
    refocus_if_invalid(st, sec, &d.msg, now_ms);
    d
}

/// A failed save re-opens the keyboard on the field the reference blames
/// (`showOSKFor(!body.text?f1:f2)`, `control-content-osk.js:167-168`; `:51-52`; `:95-96`).
fn refocus_if_invalid(st: &mut ContentState, sec: usize, msg: &str, now_ms: i64) {
    let which = match (sec, msg) {
        (0, "Message text can't be empty.") => 0,
        (0, "Date must be MM-DD, e.g. 10-04.") => 1,
        (3, "Use a name and MM-DD date.") | (4, "Use a label and MM-DD or YYYY-MM-DD date.") => {
            if st.form.as_ref().is_some_and(|f| f.trimmed(0).is_empty()) { 0 } else { 1 }
        }
        _ => return,
    };
    st.focus_target(Target::Field(which), now_ms);
}
