//! F6 — the MANAGED SCHEDULE popup (`#pop.managedschedulepop`): `showManagedSchedulePopup`
//! (`app/ui/js/managed-schedules-popup.js:77-130`) over the shared simple-pop shell.
//!
//! Trigger, verbatim (`event-popup.js:54-60`): `showEventPopup` hands the event to this popup FIRST,
//! and only when `managedScheduleInfo(ev)` accepts its metadata (`managed-schedules-popup.js:4-10`):
//! a plain object whose `ruleId` matches `/^[a-z0-9][a-z0-9_-]{0,47}$/` and whose `nominalDate`
//! matches `^\d{4}-\d{2}-\d{2}$`. A title never enables it — that is the whole point of the gate.
//!
//! Bodies:
//! * the intro sentence (`:81`), verbatim;
//! * `.managed-schedule-detail` — "Normally" + the nominal date's `FMT.dayLong` label (`:83`), plus
//!   the `Currently <label> · <reason>` note when the occurrence is already moved (`:84`);
//! * the message line (`:86`, empty on open), the eight `±N day` shift buttons (`:69-76`), the
//!   "Move to a date" field (`:94`) with its hint, and the three custom actions (`:118-125`);
//! * the "Edit recurring schedule" action (`:126`) and, when Dashboard Control is locked, the ONE
//!   "Open Dashboard Control" action instead of all of it (`:88-91`).
//!
//! Writes: `POST /api/household-schedules/override` with `{ruleId,nominalDate,action,actualDate}`
//! (`:56-63`); a collision answer keeps the popup open with the `Saved. Another occurrence …` line
//! (`:102-107`).
use serde_json::Value;

use super::simplepop::{Block, Btn, BtnKind, Mode, Spec, TextCls};
use super::simplepop_dates::Day;

/// Button ids.
pub const ACT_SAVE: u16 = 200;
pub const ACT_SKIP: u16 = 201;
pub const ACT_RESTORE: u16 = 202;
pub const ACT_EDIT: u16 = 203;
pub const ACT_UNLOCK: u16 = 204;
pub const ACT_DONE: u16 = 205;
/// The eight shift buttons own `300 + offset` in `SHIFTS` order.
pub const SHIFT_BASE: u16 = 300;

/// `try{-1,-3,-2,-1,1,2,3,7}` order and labels (`:71-74`).
pub const SHIFTS: [i64; 8] = [-7, -3, -2, -1, 1, 2, 3, 7];

/// `managedScheduleInfo(ev)` (`:4-10`), read off the event's own raw JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub kind: String,
    pub rule_id: String,
    pub nominal: Day,
    pub actual: Option<Day>,
    pub reason: String,
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

fn valid_rule(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() || b.len() > 48 {
        return false;
    }
    if !(b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) {
        return false;
    }
    b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

/// The metadata gate (`:4-10`): `null` disables the popup, so `showEventPopup` falls through.
pub fn info(raw: &Value) -> Option<Info> {
    let m = raw.get("managedSchedule")?;
    if !m.is_object() {
        return None;
    }
    let rule_id = str_of(m, "ruleId");
    let nominal = Day::parse_iso(&str_of(m, "nominalDate"))?;
    if !valid_rule(&rule_id) {
        return None;
    }
    let actual_raw = str_of(m, "actualDate");
    Some(Info {
        kind: {
            let t = str_of(m, "type");
            if t.is_empty() { "schedule".into() } else { t }
        },
        rule_id,
        nominal,
        actual: Day::parse_iso(&actual_raw).filter(|_| !actual_raw.is_empty()),
        reason: str_of(m, "reason"),
    })
}

/// `CloseScrim`-only body for the locked variant (`:88-91`).
pub fn locked_spec(title: &str, when: &str, i: &Info) -> Spec {
    Spec {
        mode: Mode::Managed,
        title: title.to_string(),
        when: when.to_string(),
        // DOM order (`:79-91`): intro, detail, message, then the one Open Dashboard Control action.
        blocks: vec![
            Block::Text(TextCls::Intro, INTRO.into()),
            detail_block(i),
            Block::Text(TextCls::Message, String::new()),
            Block::Buttons {
                cols: 1,
                gap: 8.0,
                btn_h: 0.0,
                buttons: vec![Btn::new(ACT_UNLOCK, "Open Dashboard Control")
                    .kind(BtnKind::Primary)
                    .detail("Unlock Dashboard Control to manage this household schedule.")],
            },
        ],
    }
}

/// The intro sentence (`:81`), verbatim.
pub const INTRO: &str = "Change this occurrence only. Its recurring rule and future occurrences stay the same.";
/// `managedScheduleDateInput`'s hint (`:94`).
pub const DATE_HINT: &str = "Choose a date within 90 days of the scheduled occurrence.";
/// The recurring-rule action (`:126`), verbatim.
pub const EDIT_DETAIL: &str = "Change future paydays or pickup dates in Dashboard Control.";

fn detail_block(i: &Info) -> Block {
    Block::Detail {
        label: "Normally".into(),
        value: i.nominal.long(),
        note: i.actual.filter(|a| *a != i.nominal).map(|a| {
            if i.reason.is_empty() { format!("Currently {}", a.long()) } else { format!("Currently {} · {}", a.long(), i.reason) }
        }),
    }
}

/// The full unlocked body (`:80-128`), in DOM order: intro, detail, message, the recurring action,
/// the date field, the subhead, the 4x2 shift grid and the three custom actions.
pub fn spec(title: &str, when: &str, i: &Info, message: &str) -> Spec {
    spec_with(title, when, i, message, false)
}

/// The row `actions.replaceChildren(…)` targets (`:105-107`): the `.managed-schedule-actions` div,
/// found BY ID.
///
/// It is the spec's 4th block, **not** the last one — `customActions` (Save / Skip / Restore) is
/// appended after the shift grid (`:118-125`), so a positional "replace the last block" would delete
/// the three custom actions and leave TWO `Edit recurring schedule` rows. The id is the only thing
/// that names this row, and it survives any re-ordering of the body.
fn recurring_row(blocks: &[Block]) -> Option<usize> {
    blocks.iter().position(|b| matches!(b, Block::Buttons { buttons, .. } if buttons.iter().any(|x| x.id == ACT_EDIT)))
}

/// [`spec`] with the COLLISION tail: `actions.replaceChildren(Done, Edit recurring schedule)`
/// (`:105-107`). The rest of the panel is untouched, which is what 1.5.26 does — it replaces the
/// `.managed-schedule-actions` row, never the whole body, so the shift grid and the three custom
/// actions stay live.
pub fn spec_with(title: &str, when: &str, i: &Info, message: &str, collision: bool) -> Spec {
    let mut s = unlocked_spec(title, when, i, message);
    if collision {
        // `actions.replaceChildren(Done, Edit recurring schedule)` (`:105-107`): the row that holds
        // the recurring-rule route becomes Done FIRST, then that route. The three custom actions are
        // a DIFFERENT row (`customActions`) and are untouched.
        let row = recurring_row(&s.blocks);
        if let Some(i) = row {
            s.blocks[i] = Block::Buttons {
                cols: 2,
                gap: 8.0,
                btn_h: 0.0,
                buttons: vec![
                    Btn::new(ACT_DONE, "Done").kind(BtnKind::Primary).detail("Keep both occurrences on that day."),
                    Btn::new(ACT_EDIT, "Edit recurring schedule").kind(BtnKind::Action).detail(EDIT_DETAIL),
                ],
            };
        }
    }
    s
}

fn unlocked_spec(title: &str, when: &str, i: &Info, message: &str) -> Spec {
    let current = i.actual.unwrap_or(i.nominal);
    let shifts: Vec<Btn> = SHIFTS
        .iter()
        .enumerate()
        .map(|(n, off)| {
            let label = if off.abs() == 1 { format!("{}{off} day", if *off > 0 { "+" } else { "" }) } else { format!("{}{off} days", if *off > 0 { "+" } else { "" }) };
            Btn::new(SHIFT_BASE + n as u16, &label)
        })
        .collect();
    Spec {
        mode: Mode::Managed,
        title: title.to_string(),
        when: when.to_string(),
        blocks: vec![
            Block::Text(TextCls::Intro, INTRO.into()),
            detail_block(i),
            Block::Text(TextCls::Message, message.to_string()),
            Block::Buttons {
                cols: 1,
                gap: 8.0,
                btn_h: 0.0,
                buttons: vec![Btn::new(ACT_EDIT, "Edit recurring schedule").kind(BtnKind::Action).detail(EDIT_DETAIL)],
            },
            Block::Field { value: current.iso(), hint: DATE_HINT.into() },
            Block::Text(TextCls::Subhead, "Move this occurrence".into()),
            Block::Buttons { cols: 4, gap: 8.0, btn_h: 48.0, buttons: shifts },
            Block::Buttons {
                cols: 3,
                gap: 8.0,
                btn_h: 0.0,
                buttons: vec![
                    Btn::new(ACT_SAVE, "Save chosen date").kind(BtnKind::Primary),
                    Btn::new(ACT_SKIP, "Skip this occurrence").kind(BtnKind::Danger),
                    Btn::new(ACT_RESTORE, "Restore normal date"),
                ],
            },
        ],
    }
}

/// The shift a button id stands for.
pub fn shift_of(id: u16) -> Option<i64> {
    if !(SHIFT_BASE..SHIFT_BASE + 8).contains(&id) {
        return None;
    }
    Some(SHIFTS[(id - SHIFT_BASE) as usize])
}

/// `managedSchedulePost`'s body (`:99`): `{ruleId,nominalDate,action,actualDate}`.
pub fn post_body(i: &Info, action: &str, actual: Option<Day>) -> Value {
    serde_json::json!({
        "ruleId": i.rule_id,
        "nominalDate": i.nominal.iso(),
        "action": action,
        "actualDate": actual.map(|d| d.iso()).unwrap_or_default(),
    })
}

/// The override route (`:59`).
pub const OVERRIDE_PATH: &str = "/api/household-schedules/override";

/// `managedScheduleDateLabel(iso)` (`:16`) for the collision line.
pub fn date_label(iso: &str) -> String {
    Day::parse_iso(iso).map(|d| d.long()).unwrap_or_else(|| iso.to_string())
}

/// The collision message (`:103`).
pub fn collision_message(actual: Day) -> String {
    format!("Saved. Another occurrence of this schedule is also on {}.", actual.long())
}

/// The message shown while a commit is in flight (`:97`).
pub const SAVING: &str = "Saving schedule adjustment…";
/// The invalid-date message (`:120`).
pub const BAD_DATE: &str = "Use a date in YYYY-MM-DD format.";
/// The locked-error line (`:111`).
pub const UNLOCK_AGAIN: &str = "Unlock Dashboard Control, then try again.";
