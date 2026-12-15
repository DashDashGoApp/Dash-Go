//! F22n — the Calendars page's Household Schedules rule EDITOR: `hscEditRule`
//! (`control-household-schedules.js:85-110`), its honest state, its taps and its save.
//!
//! ## 1.5.26, quoted
//! `hscEditRule(data, source, type)` clones the rule, calls `hideOSK()`, and REPLACES the whole
//! `#ctrlschedules` card body with `div.hsc-editor`: an `h3` (`Edit <label>`), the `Name`
//! `oskInput`, a per-kind section, `hscAdjustmentEditor`, and a `Save schedule` + `Cancel` row.
//! Every choice is a `hscChoice` grid whose buttons carry `on` for the current value; the OSK
//! fields are `oskInput(placeholder, value, {mode})` with `_oskSubmit` writing the typed value back
//! into the rule. Save is `:102-105`'s three guards, then `hscSave(next, "Household schedule
//! saved.")` — the WHOLE schedules document — and `renderCtrlHouseholdSchedules()`.
//!
//! ## Quirks this port reproduces
//! * `hscNewPayday` returns a rule and the list passes it as `source`, so `source?…:"Add payday"`
//!   always takes the truthy branch: a NEW rule's heading is `Edit Payday` (or `Edit Pickup 2`).
//! * The adjustment editor rewrites the whole box on every mode change (`draw()`), so the "No
//!   adjustment" grid is redrawn, not patched.
//! * `weekends` is forced TRUE whenever a payday picks a business-day mode (`:84`).
use super::super::control::{Act, Control};
use crate::data::hsc_edit::{self, Draft};
use crate::kiosk::osk_live::{Edit, OskLive};
use crate::kiosk::textfield::{Mode, TextField};

/// `/api/household-schedules` — `hscFetch`/`hscSave` (`:30-38`).
pub(crate) const HSC_PATH: &str = "/api/household-schedules";
/// `ctrlMsg("Household schedule saved.")` (`:107`).
pub(crate) const SAVED: &str = "Household schedule saved.";

/// The editor's five `oskInput` fields (`:88-97`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    /// `oskInput("label", rule.label, {mode:"text"})` (`:88`).
    Label,
    /// `oskInput("YYYY-MM-DD", rule.start, {mode:"date"})` (`:94`).
    Start,
    /// `oskInput("weeks", everyWeeks, {mode:"number"})` on a payday (`:94`).
    Weeks,
    /// The same field on a pickup (`:99`).
    PickupWeeks,
    /// `oskInput("days", adj.days, {mode:"number"})` with `maxLength = 1` (`:87`).
    AdjDays,
}

impl Field {
    /// The field's own hit tag (what a tap arrives as).
    pub fn hit_tag(&self) -> &'static str {
        match self {
            Field::Label => "osk:hsc:label",
            Field::Start => "osk:hsc:start",
            Field::Weeks => "osk:hsc:weeks",
            Field::PickupWeeks => "osk:hsc:pweeks",
            Field::AdjDays => "osk:hsc:adjdays",
        }
    }

    pub fn of_tag(tag: &str) -> Option<Field> {
        [Field::Label, Field::Start, Field::Weeks, Field::PickupWeeks, Field::AdjDays]
            .into_iter()
            .find(|f| f.hit_tag() == tag)
    }

    /// `oskInput`'s placeholder/mode and the reference's `maxLength`.
    fn spec(&self) -> (&'static str, Mode, Option<usize>) {
        match self {
            Field::Label => ("label", Mode::Text, None),
            Field::Start => ("YYYY-MM-DD", Mode::Date, None),
            Field::Weeks | Field::PickupWeeks => ("weeks", Mode::Numbers, None),
            Field::AdjDays => ("days", Mode::Numbers, Some(1)),
        }
    }

    /// `oskSetSubmit(label, "Save", …)` (`:109`) — the label field's Enter saves the form; the other
    /// fields' `_oskSubmit` only write their value back, so their Enter just closes the keyboard.
    fn submit_label(&self) -> &'static str {
        if *self == Field::Label { "Save" } else { "Enter" }
    }
}

/// The open editor: the draft rule, the live keyboard and the ONE field it is editing.
pub struct Editor {
    pub draft: Draft,
    pub seam: OskLive,
    pub field: Option<Field>,
    text: TextField,
    now: i64,
}

impl Editor {
    fn new(draft: Draft) -> Editor {
        Editor { draft, seam: OskLive::new(), field: None, text: TextField::new("", "", Mode::Text), now: 0 }
    }

    /// The field's CURRENT value — what `showOSKFor` seeds the keyboard with (`:87-97`).
    fn value_of(&self, f: Field) -> String {
        match f {
            Field::Label => self.draft.label().to_string(),
            Field::Start => self.draft.start().to_string(),
            Field::Weeks | Field::PickupWeeks => fmt_num(self.draft.every_weeks()),
            Field::AdjDays => self.draft.adj_days().to_string(),
        }
    }

    /// `showOSKFor(field)`: seed the keyboard from the rule, focus it, and centre it (`:207`).
    pub fn focus(&mut self, f: Field) {
        let (ph, mode, maxlen) = f.spec();
        let mut t = TextField::new(ph, &self.value_of(f), mode);
        if let Some(n) = maxlen {
            t = t.maxlen(n);
        }
        t = t.submit_label(f.submit_label());
        self.text = t;
        self.field = Some(f);
        self.seam.open_for(0, &mut self.text, self.now);
    }

    /// One cap: press it, then write the field's value back into the draft (`_oskSubmit`/`input`).
    pub fn key(&mut self, token: &str) -> Edit {
        if self.field.is_none() {
            return Edit::Idle;
        }
        let e = self.seam.press(token, &mut self.text, self.now);
        self.sync();
        e
    }

    /// The live field's `(tag, value, caret)` for the painter (F22m's pattern).
    pub fn osk_field(&self) -> Option<crate::scene_build::control_set::OskField> {
        let f = self.field?;
        self.seam.is_open().then(|| crate::scene_build::control_set::OskField {
            tag: f.hit_tag().to_string(),
            text: self.text.value().to_string(),
            caret: self.text.caret(),
        })
    }

    /// The field's own `input` listener / `_oskSubmit` (`:87-99`).
    fn sync(&mut self) {
        let Some(f) = self.field else { return };
        let v = self.text.value().to_string();
        match f {
            Field::Label => self.draft.set_label(&v),
            Field::Start => self.draft.set_start(&v),
            Field::Weeks | Field::PickupWeeks => self.draft.set_every_weeks(&v),
            Field::AdjDays => self.draft.set_adj_days(&v),
        }
    }

    /// Enter: `oskSubmit` closes the keyboard and (on the label field) runs the bound Save button.
    /// `true` = the page should save.
    pub fn submit(&mut self) -> bool {
        let f = self.field;
        self.sync();
        self.hide();
        f == Some(Field::Label)
    }

    /// `hideOSK()`.
    pub fn hide(&mut self) {
        self.field = None;
        self.seam.close();
    }

    pub fn is_open(&self) -> bool {
        self.field.is_some() && self.seam.is_open()
    }

    pub fn tree(&self) -> serde_json::Value {
        self.seam.tree()
    }

    /// `hscEditRule`'s `h3` text — `source ? \`Edit ${rule.label}\` : "Add payday"` (`:87`); the
    /// list ALWAYS passes a rule, so the truthy branch is the one the reference paints.
    pub fn title(&self) -> String {
        format!("Edit {}", self.draft.label())
    }
}

/// `String(number)` for a rule's `everyWeeks` (an integer in every real document).
fn fmt_num(v: f64) -> String {
    if (v.fract()).abs() < f64::EPSILON { format!("{}", v as i64) } else { format!("{v}") }
}

/// `hscDate()`: the local `YYYY-MM-DD`.
fn today(_c: &Control, now_ms: i64) -> String {
    crate::kiosk::calwrite::local_date(now_ms, &crate::time::tz::Zone::load_default())
}

/// `hsc:add:*` / `hsc:rule:edit:<id>:<0|1>`: open the editor on a new or an existing rule (`:85-86`).
/// (The `hsc:e*` prefix belongs to the OPEN editor's own controls, so a rule's `Edit` action can
/// never collide with them.)
pub(crate) fn open(c: &mut Control, rest: &str, now_ms: i64) -> Act {
    let Some(d) = c.cal_sched.as_ref() else { return Act::None };
    let draft = if let Some(id) = rest.strip_prefix("add:pickup:") {
        hsc_edit::new_pickup(id)
    } else if rest == "add:payday" || rest == "add:0" {
        hsc_edit::new_payday(d, &today(c, now_ms))
    } else if let Some(v) = rest.strip_prefix("rule:edit:").or_else(|| rest.strip_prefix("edit:")) {
        let (id, kind) = v.rsplit_once(':').unwrap_or((v, "0"));
        match hsc_edit::draft_for(d, id, kind == "1") {
            Some(x) => x,
            None => return Act::None,
        }
    } else if let Some(_slot) = rest.strip_prefix("add:1") {
        // The old painter's untyped pickup tag: resolve by which pickup is missing.
        let id = if d.pickups.iter().any(|r| r.id == "trash") { "recycling" } else { "trash" };
        hsc_edit::new_pickup(id)
    } else {
        return Act::None;
    };
    let draft = draft.with_today(&today(c, now_ms));
    let mut ed = Editor::new(draft);
    ed.now = now_ms;
    c.hsc_edit = Some(ed);
    Act::Rebuild
}

/// One editor tag. `None` = not the editor's.
pub(crate) fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Act> {
    if let Some(rest) = tag.strip_prefix("hsc:e") {
        return editor_tag(c, rest, now_ms);
    }
    // The keyboard own tags while the editor holds a field.
    let is_osp = tag.starts_with("osk:");
    if !is_osp {
        return None;
    }
    if (c.hsc_edit.as_ref().is_some_and(|e| e.is_open())) && tag == "osk:panel" {
        return Some(Act::None);
    }
    if let Some(f) = Field::of_tag(tag) {
        let mut ed = c.hsc_edit.take()?;
        ed.now = now_ms;
        ed.focus(f);
        c.hsc_edit = Some(ed);
        return Some(Act::Rebuild);
    }
    if let Some(token) = tag.strip_prefix("osk:key:") {
        let token = token.to_string();
        let mut ed = c.hsc_edit.take()?;
        let e = ed.key(&token);
        c.hsc_edit = Some(ed);
        return Some(match e {
            Edit::Submit => save_or_message(c, now_ms),
            Edit::Hide => {
                if let Some(ed) = c.hsc_edit.as_mut() {
                    ed.hide();
                }
                Act::Rebuild
            }
            _ => Act::Rebuild,
        });
    }
    if tag == "osk:submit" {
        return Some(save_or_message(c, now_ms));
    }
    if tag == "osk:hide" {
        if let Some(ed) = c.hsc_edit.as_mut() {
            ed.hide();
        }
        return Some(Act::Rebuild);
    }
    None
}

/// `oskSubmit` (`shared-osk.js:207`): close the keyboard, then run the bound button. Only the LABEL
/// field is bound to Save (`:109`).
fn save_or_message(c: &mut Control, now_ms: i64) -> Act {
    let save = match c.hsc_edit.as_mut() {
        Some(ed) => ed.submit(),
        None => return Act::None,
    };
    if save {
        return save_rule(c, now_ms);
    }
    Act::Rebuild
}

/// `Editor`'s choice/action tags (the `hsc:e…` prefix is stripped: `kind:…`, `day:…`, `save`, …).
fn editor_tag(c: &mut Control, rest: &str, now_ms: i64) -> Option<Act> {
    let (op, val) = match rest.split_once(':') {
        Some((a, b)) => (a, b),
        None => (rest, ""),
    };
    match op {
        "save" => Some(save_rule(c, now_ms)),
        "cancel" => {
            // `hscButton("Cancel","",()=>renderCtrlHouseholdSchedules())`: the list is re-read.
            c.hsc_edit = None;
            crate::kiosk::apps::control_pages::calendars::load(c, 5);
            Some(Act::Rebuild)
        }
        _ => {
            let mut ed = c.hsc_edit.take()?;
            match op {
                "kind" => ed.draft.set_kind(val),
                "day" => ed.draft.toggle_day(val.parse().unwrap_or(0)),
                "nth" => ed.draft.set_nth(val.parse().unwrap_or(1)),
                "wd" => ed.draft.set_weekday(val),
                "pwd" => ed.draft.set_weekday(val),
                "adj" => ed.draft.set_adj_mode(val),
                "wknd" => ed.draft.toggle_weekends(),
                "hol" => ed.draft.toggle_layer(val),
                _ => {
                    c.hsc_edit = Some(ed);
                    return None;
                }
            }
            c.hsc_edit = Some(ed);
            Some(Act::Rebuild)
        }
    }
}

/// `hscEditRule`'s Save handler (`:102-107`): the three guards, then the WHOLE schedules document.
fn save_rule(c: &mut Control, now_ms: i64) -> Act {
    let Some(d) = c.cal_sched.clone() else { return Act::None };
    let (problem, draft) = {
        let Some(ed) = c.hsc_edit.as_mut() else { return Act::None };
        // `rule.label = label.value.trim()` before the guard, and the trim is what is saved.
        let trimmed = ed.draft.label().trim().to_string();
        ed.draft.set_label(&trimmed);
        (ed.draft.validate().map(str::to_string), ed.draft.clone())
    };
    if let Some(msg) = problem {
        c.msg = msg;
        if c.msg == "Give this schedule a name."
            && let Some(ed) = c.hsc_edit.as_mut() {
                ed.now = now_ms;
                ed.focus(Field::Label);
            }
        return Act::Rebuild;
    }
    // FX57: the POST is built from a CLONE of the document and the draft, so nothing is borrowed
    // across the request; the editor keeps painting while the write is out (1.5.26 awaits
    // `hscSave` with the form still mounted, `:102-107`). The answer closes it, sets the line and
    // re-reads the card (`calendars::After::RuleSaved`).
    let next = draft.into_schedules(&d);
    let body = d.save_body(&next);
    let (port, token) = (c.port(), c.token());
    if crate::kiosk::apps::control_pages::ctl_lane::post_plain(port, token.as_deref(), crate::kiosk::apps::control_pages::ctl_lane::CAL_HSC_WRITE, HSC_PATH, &body) {
        c.cal_after = Some(super::calendars::After::RuleSaved);
    }
    Act::Rebuild
}
