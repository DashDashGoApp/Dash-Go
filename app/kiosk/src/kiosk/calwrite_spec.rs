//! FX62-2 — the calendar writeback FORM's paint spec (`calendarWritebackFormLabels` +
//! `calendarWritebackCalendarPicker`'s copy), split out of `calwrite_tap` for the 400-line guard.
//!
//! A pure move: `spec_for` is the same function, reading the same `Form` state, and
//! `calwrite_tap::spec_for` re-exports it so no caller changes.
use super::calwrite::{self as cw, Form};
use crate::scene_build::wbform;

pub(super) fn spec_for(f: &Form) -> wbform::Spec {
    let (title, when, save, note) = cw::labels(f.event.is_some(), f.scope);
    let fixed = f.event.is_some() || f.calendars.len() == 1;
    // `calendarWritebackCalendarCopy(choice, detail)` (`calendar-event-form.js:63-71`): the meta
    // line is the provider label plus ` · ` and the row's own detail — `This edit stays here` on the
    // fixed row of an existing event, `Choose calendar` on the picker trigger.
    let detail = if f.event.is_some() { "This edit stays here" } else { "Choose calendar" };
    let (cal_name, cal_meta) = match f.selected() {
        Some(c) => (c.name.clone(), format!("{} \u{b7} {detail}", c.provider)),
        None => ("Calendar unavailable".to_string(), "Dashboard edits are no longer enabled \u{b7} Return to the event and refresh Calendar Manager.".to_string()),
    };
    let help = if f.event.is_some() {
        "This edit stays in the original private calendar."
    } else if f.calendars.len() == 1 {
        "This is the only calendar currently enabled for Dashboard edits."
    } else {
        "Choose a calendar explicitly enabled for Dashboard edits."
    };
    let options = if fixed {
        Vec::new()
    } else {
        f.calendars.iter().map(|c| (c.name.clone(), c.provider.clone(), c.source == f.source)).collect()
    };
    wbform::Spec {
        title,
        when,
        note: note.to_string(),
        cal_name,
        cal_meta,
        cal_help: help.to_string(),
        cal_unavailable: false,
        cal_fixed: fixed,
        options_open: f.options_open && !options.is_empty(),
        options,
        values: f.values.clone(),
        all_day: f.all_day,
        more_open: f.more_open,
        save,
        error: f.error.clone(),
    }
}
