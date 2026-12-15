//! FX66-1/FX66-2 — the People card's two inline editors and their numeric keypad: `peopleRenameForm`
//! and `peopleInboxPINForm` / `peopleOpenInboxPINKeypad` (`app/ui/js/control-people.js:216-243`,
//! `control-people-pin-keypad.js`).
//!
//! 1.5.26 keeps THREE mutually exclusive row states in `CTRL_PEOPLE_STATE` (`:2`): `editing` (the
//! rename form replaces the action row), `pinEditing` (the inbox-PIN form replaces it) and `confirm`
//! (a confirm card). Pressing `Rename` / `Set inbox PIN` only moves that state and re-renders — the
//! keyboard is raised by the FIELD's own tap (`oskInput`'s `showOSKFor`, `control-content-osk.js:97`);
//! the numeric keypad is a separate fixed overlay (`#people-inbox-pin-keypad`) that the two entry
//! buttons open, and it commits its digits back to the form only on `OK`.
//!
//! State lives here (not in `control.rs`) so the page's router stays a thin dispatch.
use serde_json::{json, Value};

use crate::kiosk::apps::control::{Act, Control};

use super::control::{people_op, people_person, put, submit, After};
use super::control_osk::Target;
use super::ctl_lane;
use crate::data::settings_page as api;

/// `CTRL_PEOPLE_STATE.editing` — `peopleRenameForm` and the name it is editing.
#[derive(Clone, Debug)]
pub struct RenameForm {
    pub id: String,
    /// The input's value (`peopleNameInput`'s field): seeded with the current name (`:227`), then
    /// whatever the live keyboard writes.
    pub value: String,
}

/// Which of `peopleInboxPINForm`'s two fields the keypad is editing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PinField {
    Pin,
    Confirm,
}

/// `CTRL_PEOPLE_STATE.pinEditing` — `peopleInboxPINForm`'s two committed fields plus the keypad's
/// own working state (`PEOPLE_INBOX_PIN_KEYPAD`).
#[derive(Clone, Debug)]
pub struct PinForm {
    pub id: String,
    pub pin: String,
    pub confirm: String,
    /// The keypad's DRAFT digits (`state.value`); committed to a field only by `OK`.
    pub draft: String,
    /// `.people-pin-keypad-notice`'s line.
    pub notice: String,
    /// `Some` while the keypad is open on that field.
    pub keypad: Option<PinField>,
}

/// What the fixed keypad paints (`peopleOpenInboxPINKeypad`'s panel).
pub struct KeypadView<'a> {
    pub title: &'static str,
    pub detail: &'static str,
    /// `state.value` — the DRAFT digits, shown as a `•` run.
    pub value: &'a str,
    pub notice: &'a str,
}

impl RenameForm {
    /// `peopleRenameForm(person)` — the field opens on the person's current name (`:227`).
    pub fn open(person: &Value) -> RenameForm {
        let id = person.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
        let value = person.get("name").and_then(|n| n.as_str()).unwrap_or("").trim().to_string();
        RenameForm { id, value }
    }
}

impl PinForm {
    pub fn open(person: &Value) -> PinForm {
        let id = person.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
        PinForm { id, pin: String::new(), confirm: String::new(), draft: String::new(), notice: String::new(), keypad: None }
    }

    /// `person.inboxPinConfigured` picks the labels (`:113` "Change"/"Set", `:131` title).
    pub fn configured(person: &Value) -> bool {
        person.get("inboxPinConfigured").and_then(|b| b.as_bool()) == Some(true)
    }

    pub fn value(&self, f: PinField) -> &str {
        match f {
            PinField::Pin => &self.pin,
            PinField::Confirm => &self.confirm,
        }
    }

    /// `peopleInboxPINField`'s closed state (`:76-84`): `"•".repeat(digits)` or `Tap to enter`, and
    /// the trailing action caption (`Edit` / `Open keypad`).
    pub fn entry(&self, f: PinField) -> (String, &'static str) {
        let n = self.value(f).chars().count();
        if n > 0 {
            ("\u{2022}".repeat(n), "Edit")
        } else {
            ("Tap to enter".to_string(), "Open keypad")
        }
    }

    /// The open keypad's panel copy (`peopleOpenInboxPINKeypad({title,detail})`, `:113-116`).
    pub fn keypad_view(&self) -> Option<KeypadView<'_>> {
        let f = self.keypad?;
        let (title, detail) = match f {
            PinField::Pin => ("New personal inbox PIN", "Choose 4\u{2013}8 digits for this shared-display inbox."),
            PinField::Confirm => ("Repeat personal inbox PIN", "Enter the same 4\u{2013}8 digits again."),
        };
        Some(KeypadView { title, detail, value: &self.draft, notice: &self.notice })
    }
}

/// `peopleRow`'s Rename / Set-inbox-PIN press arms (`:316-317`): open one form, clear the others.
/// `None` = not one of this module's tags.
pub(crate) fn tap(c: &mut Control, tag: &str) -> Option<Act> {
    let rest = tag.strip_prefix("set:people:")?;
    let (op, id) = rest.split_once(':').unwrap_or((rest, ""));
    match op {
        // `CTRL_PEOPLE_STATE.editing=person.id; pinEditing=""; confirm=null; renderCtrlPeople()`.
        "rename" => {
            let person = people_person(c, id);
            if person.is_null() {
                return Some(Act::None);
            }
            let form = RenameForm::open(&person);
            put(c, |s| {
                s.rename = Some(form);
                s.pin_form = None;
                s.confirm = None;
            });
            Some(Act::Rebuild)
        }
        // `CTRL_PEOPLE_STATE.pinEditing=person.id; editing=""; confirm=null;`.
        "pin" => {
            let person = people_person(c, id);
            if person.is_null() {
                return Some(Act::None);
            }
            let form = PinForm::open(&person);
            put(c, |s| {
                s.pin_form = Some(form);
                s.rename = None;
                s.confirm = None;
            });
            Some(Act::Rebuild)
        }
        _ => None,
    }
}

/// The forms' own buttons and the keypad's caps (`pp:*`). `None` = not this module's tag.
pub(crate) fn press(c: &mut Control, tag: &str) -> Option<Act> {
    let rest = tag.strip_prefix("pp:")?;
    match rest {
        // `peopleRenameForm`'s `Cancel` / `peopleInboxPINForm`'s `Cancel` (`:237`, `:137`).
        "cancel" => {
            put(c, |s| {
                s.rename = None;
                s.pin_form = None;
            });
            Some(Act::Rebuild)
        }
        // `Save name` (`:230-236`).
        "rename-save" => Some(rename_save(c)),
        // The PIN form's `Set/Change inbox PIN` (`:128-135`).
        "pin-save" => Some(pin_save(c)),
        r if r.starts_with("edit:") => Some(open_field(c, &r[5..])),
        r => Some(key(c, r)),
    }
}

/// `peopleInboxPINField`'s entry button (`:83`): open the keypad seeded with that field's value.
fn open_field(c: &mut Control, which: &str) -> Act {
    let field = match which {
        "pin" => PinField::Pin,
        "confirm" => PinField::Confirm,
        _ => return Act::None,
    };
    let mut opened = false;
    put(c, |s| {
        // `peopleOpenInboxPINKeypad` starts with `if(typeof hideOSK==="function")hideOSK();` (`:32`):
        // the shared text keyboard never sits under the numeric overlay.
        s.osk.hide();
        if let Some(p) = s.pin_form.as_mut() {
            p.draft = p.value(field).to_string();
            p.notice.clear();
            p.keypad = Some(field);
            opened = true;
        }
    });
    if opened { Act::Rebuild } else { Act::None }
}

/// One keypad cap (`peopleOpenInboxPINKeypad`'s `appendDigit`/`erase`/`clear`/`submit`/`close`,
/// `control-people-pin-keypad.js:63-88`): ≤8 digits, a 4–8 digit `OK`, and the three notice lines.
fn key(c: &mut Control, rest: &str) -> Act {
    // `cbtn(digit, …)`'s own press tag is `pp:d:<digit>`; the four named caps are bare.
    let rest = rest.strip_prefix("d:").unwrap_or(rest);
    let mut edited = false;
    put(c, |s| {
        let Some(p) = s.pin_form.as_mut() else { return };
        if p.keypad.is_none() {
            return;
        }
        match rest {
            "close" => {
                p.keypad = None;
                p.draft.clear();
                p.notice.clear();
            }
            "clear" => {
                p.draft.clear();
                p.notice.clear();
            }
            "erase" => {
                p.draft.pop();
                p.notice.clear();
            }
            "ok" => {
                if !(4..=8).contains(&p.draft.chars().count()) {
                    p.notice = "Enter 4\u{2013}8 digits, or tap Cancel.".into();
                } else {
                    let f = p.keypad.take().unwrap_or(PinField::Pin);
                    let v = std::mem::take(&mut p.draft);
                    match f {
                        PinField::Pin => p.pin = v,
                        PinField::Confirm => p.confirm = v,
                    }
                    p.notice.clear();
                }
            }
            d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
                if p.draft.chars().count() >= 8 {
                    p.notice = "A personal inbox PIN can have at most 8 digits.".into();
                } else {
                    p.draft.push_str(d);
                    p.notice.clear();
                }
            }
            _ => return,
        }
        edited = true;
    });
    if edited { Act::Rebuild } else { Act::None }
}

/// `Save name`: trim, refuse an empty name and re-raise the field
/// (`if(!name){ctrlMsg("Enter a household member name.");showOSKFor(input);return;}`), else post
/// `{op:"rename",id,name}` through the page's own people write.
fn rename_save(c: &mut Control) -> Act {
    let Some((id, stored)) = c.settingspage.as_ref().and_then(|s| s.rename.as_ref()).map(|r| (r.id.clone(), r.value.clone())) else {
        return Act::None;
    };
    // The keyboard edits the seam's field; that field IS the input, so it wins while focused.
    let value = live_rename(c, &id).unwrap_or(stored);
    let name = value.trim().to_string();
    if name.is_empty() {
        c.msg = "Enter a household member name.".into();
        let _ = super::control_osk::focus_tag(c, &format!("osk:people:rename:{id}"), c.now_ms);
        return Act::Rebuild;
    }
    put(c, |s| {
        if let Some(r) = s.rename.as_mut() {
            r.value = name.clone();
        }
    });
    people_op(c, json!({ "op": "rename", "id": id, "name": name }))
}

/// The seam's live value while it edits THIS form's field.
pub(crate) fn live_rename(c: &Control, id: &str) -> Option<String> {
    let s = c.settingspage.as_ref()?;
    let open = s.osk.target == Some(Target::PeopleRename(id.to_string()));
    open.then(|| s.osk.value())
}

/// The PIN form's submit (`:128-135`): the digit test, then the match test, each re-opening the
/// offending field with the JS's own line; only a valid pair posts `/inbox-pin/set`.
fn pin_save(c: &mut Control) -> Act {
    let Some((id, pin, confirm)) = c.settingspage.as_ref().and_then(|s| s.pin_form.as_ref()).map(|p| (p.id.clone(), p.pin.clone(), p.confirm.clone())) else {
        return Act::None;
    };
    let valid = |v: &str| (4..=8).contains(&v.chars().count()) && v.chars().all(|ch| ch.is_ascii_digit());
    if !valid(&pin) {
        c.msg = "Personal inbox PINs use 4 to 8 digits.".into();
        return reopen(c, PinField::Pin);
    }
    if pin != confirm {
        c.msg = "The personal inbox PIN entries do not match.".into();
        return reopen(c, PinField::Confirm);
    }
    submit(
        c,
        ctl_lane::SET_PEOPLE_W,
        api::PEOPLE_INBOX_SET,
        json!({ "personId": id, "pin": pin }),
        Some(After::People { msg: "Personal inbox PIN saved.".into(), fail: "Personal inbox PIN could not be updated" }),
    );
    Act::Rebuild
}

/// `openPINField(key)` after a refused save (`:127-134`).
fn reopen(c: &mut Control, f: PinField) -> Act {
    put(c, |s| {
        if let Some(p) = s.pin_form.as_mut() {
            p.draft = p.value(f).to_string();
            p.notice.clear();
            p.keypad = Some(f);
        }
    });
    Act::Rebuild
}
