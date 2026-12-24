//! F22j-b — the Settings page's LIVE OSK seam: the three text fields 1.5.26 gives a keyboard
//! (`oskInput` inside `locEditor`'s Search row, `peopleAddForm`'s name field and `peopleRow`'s
//! rename field) driven by the SAME machinery every other surface uses (`kiosk::osk_live` +
//! `kiosk::textfield`), not a second keyboard.
//!
//! ## What 1.5.26 does (`control-location-lock.js:63`, `control-people.js:186-235`)
//! `oskInput(placeholder, value)` builds `input.oskfield`; `showOSKFor(q)` is the FIELD's own
//! click/focus handler (`control-content-osk.js:97-98`), and `oskSetSubmit(input, label, fn)` binds
//! the keyboard's submit to the page's own button (`oskSubmit` → `fn`, `shared-osk.js:207`). So:
//! a tap on the field opens the keyboard seeded with the field's current value, a cap edits it, and
//! Enter runs the SAME click the on-screen button would — `Search` for the city term, `Add` for a
//! new person, `Save` for a rename.
//!
//! ## This seam
//! One [`Seam`] per Control instance holds the live keyboard, the ONE field it is editing (a
//! `showOSKFor` retarget re-seeds it) and the target identity. The page's tap router is the only
//! caller: `osk:<field>` focuses, `osk:key:<token>` presses, `osk:submit` closes and hands back
//! `(target, value)` so the page can run its existing write, `osk:hide` closes.
use serde_json::json;

use crate::kiosk::osk_live::{Edit, OskLive};
use crate::kiosk::textfield::{Mode, TextField};

/// The three fields the Settings page gives a keyboard (1.5.26's `oskInput` call sites).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Target {
    /// `locEditor`'s `q` (`control-location-lock.js:63`).
    LocationSearch,
    /// `peopleAddForm`'s name field (`control-people.js:199`).
    PeopleAdd,
    /// `peopleRenameForm`'s name field (`:227`), carrying the person id.
    PeopleRename(String),
    /// `Lists management`'s `oskInput("New list name")` (`control-todo.js:240`).
    TodoNewList,
}

impl Target {
    /// The FIELD's own hit tag — what the painter's `p.hit` carries and a tap arrives as.
    pub fn hit_tag(&self) -> String {
        match self {
            Target::LocationSearch => "osk:loc:search".into(),
            Target::PeopleAdd => "osk:people:add".into(),
            Target::PeopleRename(id) => format!("osk:people:rename:{id}"),
            Target::TodoNewList => "osk:todo:new".into(),
        }
    }

    /// Parse a hit tag back into a target (`None` for anything that is not a Settings field).
    pub fn of_tag(tag: &str) -> Option<Target> {
        match tag {
            "osk:loc:search" => Some(Target::LocationSearch),
            "osk:people:add" => Some(Target::PeopleAdd),
            "osk:todo:new" => Some(Target::TodoNewList),
            _ => tag.strip_prefix("osk:people:rename:").map(|id| Target::PeopleRename(id.to_string())),
        }
    }

    /// The placeholder the reference paints (`Person name` / `city name (e.g. Chicago)`).
    fn placeholder(&self) -> &'static str {
        match self {
            Target::LocationSearch => "city name (e.g. Chicago)",
            Target::TodoNewList => "New list name",
            _ => "Person name",
        }
    }

    fn maxlen(&self) -> usize {
        match self {
            Target::LocationSearch => 120,
            // `peopleNameInput` sets `input.maxLength = 64` (`control-people.js:188`).
            _ => 64,
        }
    }

    /// The submit label the keyboard's Enter key shows (`oskSetSubmit(q, "Search" | "Add" | "Save")`).
    fn submit_label(&self) -> &'static str {
        match self {
            Target::LocationSearch => "Search",
            Target::PeopleAdd => "Add",
            Target::PeopleRename(_) => "Save",
            // `oskSetSubmit(newList,"Create",…)` (`control-todo.js:261`).
            Target::TodoNewList => "Create",
        }
    }
}

/// The live keyboard + the field it is editing.
pub struct Seam {
    pub osk: OskLive,
    pub target: Option<Target>,
    field: TextField,
}

impl Default for Seam {
    fn default() -> Seam { Seam::new() }
}

impl Seam {
    pub fn new() -> Seam {
        Seam { osk: OskLive::new(), target: None, field: TextField::new("", "", Mode::Text) }
    }

    /// `showOSKFor(field)`: retarget the keyboard and seed it with the field's CURRENT value (the
    /// rename form opens on the person's name, `control-people.js:227`).
    pub fn focus(&mut self, t: Target, initial: &str, now_ms: i64) {
        self.field = TextField::new(t.placeholder(), initial, Mode::Text)
            .maxlen(t.maxlen())
            .submit_label(t.submit_label());
        self.target = Some(t);
        self.osk.open_for(0, &mut self.field, now_ms);
    }

    /// One cap (`osk_live::token_of`'s grammar): `SHIFT`, `?123`, `space`, `⌫`, a literal label, …
    pub fn key(&mut self, token: &str, now_ms: i64) -> Edit {
        if self.target.is_none() {
            return Edit::Idle;
        }
        self.osk.press(token, &mut self.field, now_ms)
    }

    /// The field's live value.
    pub fn value(&self) -> String {
        self.field.value().to_string()
    }

    /// The field's caret as a CHAR offset — the painted caret bar's column (`F22m`).
    pub fn caret(&self) -> usize {
        self.field.caret()
    }

    /// The keyboard's row tree for the CURRENT state (what `build_osk_panel` paints).
    pub fn tree(&self) -> serde_json::Value {
        self.osk.tree()
    }

    /// Enter / the keyboard's submit key: close the keyboard and hand the page `(target, trimmed)` —
    /// `oskSubmit` then runs the bound button's own click (`shared-osk.js:207`).
    pub fn submit(&mut self) -> Option<(Target, String)> {
        let t = self.target.clone()?;
        let v = self.field.value().trim().to_string();
        self.hide();
        Some((t, v))
    }

    /// `hideOSK()` — the target is cleared, the keyboard state stays (the reference keeps
    /// `_oskLayer`/`_oskShift` between opens; `OskLive::close` is that same one operation).
    pub fn hide(&mut self) {
        self.target = None;
        self.osk.close();
    }

    pub fn is_open(&self) -> bool {
        self.target.is_some() && self.osk.is_open()
    }
}

/// The Settings page's OSK taps: focus a field, press a cap, submit (Enter) or hide.
/// `on_tap` is the page's ONLY keyboard entry point (`control.rs::tap` claims every `osk:` tag).
pub(crate) fn on_tap(c: &mut super::super::control::Control, tag: &str, now_ms: i64) -> Option<super::super::control::Act> {
    use super::control::put;
    use super::super::control::Act;
    // ---- F22j-b/F22m: the OSK text seam (every `oskInput` field on this page) ----
    if Target::of_tag(tag).is_some() {
        return focus_tag(c, tag, now_ms);
    }
    if let Some(token) = tag.strip_prefix("osk:key:") {
        let token = token.to_string();
        let editing_search = c.settingspage.as_ref().is_some_and(|s| s.osk.target == Some(Target::LocationSearch));
        // A cap EDITS the field; only Enter (`osk:submit`) or Hide closes the keyboard, exactly
        // `shared-osk.js`'s `oskSubmit`/`hideOSK`.
        let (val, edit) = {
            let mut st = c.settingspage.take().unwrap_or_default();
            let e = st.osk.key(&token, now_ms);
            let v = st.osk.value();
            // FX66-1: `peopleRenameForm`'s input IS the field the keyboard edits, so its live value
            // must move with every cap — the form repaints from it and `Save name` posts it.
            if let Some(Target::PeopleRename(id)) = st.osk.target.clone()
                && let Some(r) = st.rename.as_mut().filter(|r| r.id == id) {
                    r.value = v.clone();
                }
            c.settingspage = Some(st);
            (v, e)
        };
        if editing_search {
            put(c, |s| s.search = val);
        }
        // F22m: the keyboard's OWN `osksubmit`/`hide` caps are the page's own actions — a cap press
        // runs `oskSubmit`/`hideOSK` (`shared-osk.js:70-81,207`), so Enter submits the bound button
        // and Hide closes the keyboard, exactly like the tags below.
        if edit == Edit::Submit {
            return submit(c, now_ms);
        }
        if edit == Edit::Hide {
            put(c, |s| s.osk.hide());
        }
        return Some(Act::Rebuild);
    }
    if tag == "osk:submit" {
        return submit(c, now_ms);
    }
    if tag == "osk:hide" {
        put(c, |s| s.osk.hide());
        return Some(Act::Rebuild);
    }
    None
}

/// `showOSKFor(field)`: focus `tag`'s field and raise the keyboard seeded with its CURRENT value
/// (the rename form opens on the person's name, `control-people.js:227`). Shared by the page's tap
/// router and the "enter a name first" paths that re-focus the field.
pub(crate) fn focus_tag(c: &mut super::super::control::Control, tag: &str, now_ms: i64) -> Option<super::super::control::Act> {
    use super::control::{people_person, put};
    use super::super::control::Act;
    let t = Target::of_tag(tag)?;
    let initial = match &t {
        Target::LocationSearch => c.settingspage.as_ref().map(|s| s.search.clone()).unwrap_or_default(),
        Target::PeopleAdd | Target::TodoNewList => String::new(),
        // FX66-1: the rename form's input value (seeded with the person's name when the form opened,
        // moved by every cap) — `showOSKFor` seeds the keyboard from `input.value` (`control-people.js:227`).
        Target::PeopleRename(id) => c
            .settingspage
            .as_ref()
            .and_then(|s| s.rename.as_ref().filter(|r| &r.id == id).map(|r| r.value.clone()))
            .unwrap_or_else(|| people_person(c, id).get("name").and_then(|n| n.as_str()).unwrap_or("").to_string()),
    };
    put(c, |s| s.osk.focus(t, &initial, now_ms));
    Some(Act::Rebuild)
}

/// The button beside a field: submits that field while it is being typed in, else opens it. A name
/// typed into some other field is never taken for this one's.
pub(crate) fn add_button(c: &mut super::super::control::Control, tag: &str, now_ms: i64) -> Option<super::super::control::Act> {
    let live = c.settingspage.as_ref().and_then(|s| s.osk.target.as_ref()).is_some_and(|t| Some(t) == Target::of_tag(tag).as_ref());
    if live { submit(c, now_ms) } else { focus_tag(c, tag, now_ms) }
}

/// The keyboard's Enter (`oskSubmit`, `shared-osk.js:70-81,207`): close the keyboard and run the
/// button the field is bound to — `Search` (`set:loc:search`), `Add`/`Save`
/// (`POST /api/household/people`). The page's `osk:submit` tag and the painted `osksubmit` cap both
/// land here.
fn submit(c: &mut super::super::control::Control, now_ms: i64) -> Option<super::super::control::Act> {
    use super::control::{people_op, put};
    use super::super::control::Act;
    let submitted = c.settingspage.as_mut().and_then(|s| s.osk.submit());
    let Some((t, v)) = submitted else { return Some(Act::None) };
    match t {
        Target::LocationSearch => {
            put(c, |s| s.search = v);
            super::control::tap(c, "set:loc:search", now_ms)
        }
        Target::TodoNewList => Some(super::control_todo_acts::create_list(c, &v)),
        Target::PeopleAdd | Target::PeopleRename(_) => {
            if v.is_empty() {
                c.msg = "Enter a household member name.".into();
                return Some(Act::Rebuild);
            }
            let body = match &t {
                Target::PeopleRename(id) => json!({ "op": "rename", "id": id, "name": v }),
                _ => json!({ "op": "add", "name": v }),
            };
            Some(people_op(c, body))
        }
    }
}
