//! F13-lists-prompt — the two card shapes 1.5.26 puts over the list body, ported from
//! `app/ui/lists-actions.js` + `app/ui/lists-people.js` + `app/ui/lists.css`:
//!
//! * **the INLINE compose card** (`promptText`, `lists-actions.js:76-140`): `section.lists-prompt`
//!   is PREPENDED to `#listsapp-body` (`host.prepend(wrap)`), so the toolbar goes away
//!   (`.lists-app.compose-open .lists-toolbar{display:none}`) while the quick-add row, the people
//!   row and every task row stay painted BELOW it. `.lists-prompt{display:grid;gap:10px;margin:0 0
//!   12px;padding:14px;border:1px solid var(--line);border-radius:18px;background:
//!   linear-gradient(var(--panel),var(--panel)),var(--bg);box-shadow:0 10px 26px rgba(0,0,0,.22)}`.
//! * **the MODAL** (`confirmListsAction`, `:141-176`, and `choosePerson`, `lists-people.js:85-113`):
//!   `div.lists-modal-backdrop{position:absolute;inset:0;z-index:5;display:flex;align-items:center;
//!   justify-content:center;padding:18px;background:rgba(0,0,0,.48);backdrop-filter:blur(2px)}`
//!   holding `section.lists-prompt.lists-confirm|lists-person-picker.lists-modal`
//!   (`width:min(560px,100%);max-height:min(70vh,540px);overflow:auto`). It is CENTRED IN THE PANEL
//!   and `renderTasks` bails while a prompt is up, so the body behind it is the pre-prompt picture
//!   with only its toolbar hidden. F12 painted the delete confirmation as an inline card that
//!   REPLACED the body; this module is that fix, and `listsapp_confirm` is its witness.
use crate::data::todo_api::Person;
use crate::kiosk::textfield::TextField;
use crate::render::Replay;

use super::hit::Hit;
use super::lists_body::{self as body, run_center, style, Prompt, ACCENT, CARD, DIM, FG, LINE, PANEL2};
use super::Builder;

/// `.lists-prompt` metrics (shared by both shapes). `border:1px`, so the CONTENT box starts one
/// pixel inside the border and the card's height carries both borders.
pub const PAD: f64 = 14.0;
const BORDER: f64 = 1.0;
/// The detail line's box: `.lists-prompt-detail{line-height:1.35}` at the app's 15 px base —
/// `floor(15*1.35) = 20`? No: the witness puts the actions at +73 from the card top, i.e. an 18 px
/// detail box, which is `floor(14*1.35)` — the detail DOES carry its own `font-size:14px`.
const DETAIL_LH: f64 = 18.0;
pub const GAP: f64 = 10.0;
/// `.lists-prompt-actions button{min-width:120px;min-height:50px}`.
pub const ACT_H: f64 = 50.0;
const ACT_MIN_W: f64 = 120.0;
/// `.lists-modal`/`.lists-person-choice{min-height:42px}` and the choice grid's gap.
pub const CHOICE_H: f64 = 42.0;
const CHOICE_GAP: f64 = 8.0;
const CHOICE_MIN_W: f64 = 110.0;
/// `.lists-modal-backdrop{padding:18px}`.
const BACKDROP_PAD: f64 = 18.0;

/// `.lists-prompt-label{font-size:16px;line-height:1.25}` — an explicit line-height FLOORS.
fn label_lh() -> f64 { (16.0f64 * 1.25).floor() }
/// `.lists-prompt-detail{font-size:14px;line-height:1.35}`.
fn detail_lh(_rp: &mut Replay) -> f64 { DETAIL_LH }

/// The inline compose card at `[x, y, w, 0]`; returns the y below it.
#[allow(clippy::too_many_arguments)]
pub fn card(
    b: &mut Builder,
    r: [f64; 4],
    p: &Prompt,
    field: Option<&TextField>,
    key: &str,
    rp: &mut Replay,
    hits: &mut Vec<Hit>,
    fields: &mut Vec<[f64; 4]>,
) -> f64 {
    let lh = label_lh();
    let h = BORDER * 2.0 + PAD * 2.0 + lh + GAP + 54.0 + GAP + ACT_H;
    let card = [r[0], r[1], r[2], h];
    let (cx, cw) = (card[0] + BORDER + PAD, (card[2] - 2.0 * (BORDER + PAD)).max(0.0));
    let prompt_key = format!("{key}>section.lists-prompt[0]");
    let st = style(CARD, LINE, 1.0, 18.0, FG, 16.0, "400");
    b.push_box(card, &st, &prompt_key);
    let label_st = style("transparent", LINE, 0.0, 0.0, FG, 16.0, "850");
    let lw = cw;
    b.push_text([cx, card[1] + BORDER + PAD, lw, lh], &p.label, &label_st, rp, &format!("{prompt_key}>label.lists-prompt-label[0]~t0"));

    let input = [cx, card[1] + BORDER + PAD + lh + GAP, lw, 54.0];
    if let Some(f) = field {
        let (sans, _) = crate::render::fontpresets::preset_stacks("default");
        let look = crate::kiosk::textfield_paint::FieldLook::new(sans);
        crate::kiosk::textfield_paint::paint(b, input, f, &look, &format!("{prompt_key}>input.lists-prompt-input[1]"), rp);
    }
    fields.push(input);

    // `.lists-prompt-actions{justify-content:flex-end;gap:10px}` with Cancel then Save (`:113`).
    let by = input[1] + input[3] + GAP;
    let save = [card[0] + card[2] - BORDER - PAD - ACT_MIN_W, by, ACT_MIN_W, ACT_H];
    let cancel = [save[0] - GAP - ACT_MIN_W, by, ACT_MIN_W, ACT_H];
    let plain = style(CARD, LINE, 1.0, 14.0, FG, 15.0, "850");
    let accent = style(CARD, ACCENT, 1.0, 14.0, ACCENT, 15.0, "850");
    let acts_key = format!("{prompt_key}>div.lists-prompt-actions[2]");
    let cancel_key = format!("{acts_key}>button.lists-prompt-cancel[0]");
    b.push_box(cancel, &plain, &cancel_key);
    run_center(b, cancel, &p.cancel_label, &plain, rp, &format!("{cancel_key}~t0"));
    let save_key = format!("{acts_key}>button.lists-prompt-save[1]");
    b.push_box(save, &accent, &save_key);
    run_center(b, save, "Save", &accent, rp, &format!("{save_key}~t0"));
    hits.push(Hit::new(cancel, "cancel".into()));
    hits.push(Hit::new(save, "save".into()));
    card[1] + h + 12.0 // `.lists-prompt{margin:0 0 12px}`
}

/// The `.lists-modal-backdrop` + centred `section.lists-prompt.lists-modal` inside `panel`.
/// `choices` paints the person picker's grid between the detail and the actions.
pub fn modal(b: &mut Builder, panel: [f64; 4], p: &Prompt, people: &[Person], key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) {
    let backdrop = style("rgba(0, 0, 0, 0.48)", LINE, 0.0, 0.0, FG, 16.0, "400");
    let root_key = format!("{key}>div.lists-modal-backdrop[0]");
    b.push_box(panel, &backdrop, &root_key);
    let lh = label_lh();
    let with_detail = p.detail.is_some();
    let dlh = if with_detail { detail_lh(rp) } else { 0.0 };
    let choices_h = if p.kind == body::Kind::Users { GAP + CHOICE_H } else { 0.0 };
    let h = BORDER * 2.0 + PAD * 2.0 + lh + if with_detail { GAP + dlh } else { 0.0 } + choices_h + GAP + ACT_H;
    let w = (panel[2] - 2.0 * BACKDROP_PAD).clamp(0.0, 560.0);
    let card = [panel[0] + (panel[2] - w) / 2.0, panel[1] + ((panel[3] - h) / 2.0).max(0.0), w, h];
    let (cx, cw) = (card[0] + BORDER + PAD, (card[2] - 2.0 * (BORDER + PAD)).max(0.0));
    let cls = if p.kind == body::Kind::Users { "section.lists-prompt.lists-person-picker.lists-modal[0]" } else { "section.lists-prompt.lists-confirm.lists-modal[0]" };
    let prompt_key = format!("{root_key}>{cls}");
    let st = style(PANEL2, LINE, 1.0, 18.0, FG, 16.0, "400");
    b.push_box(card, &st, &prompt_key);
    let lw = cw;
    let label_st = style("transparent", LINE, 0.0, 0.0, FG, 16.0, "850");
    b.push_text([cx, card[1] + BORDER + PAD, lw, lh], &p.label, &label_st, rp, &format!("{prompt_key}>div.lists-prompt-label[0]~t0"));

    let mut y = card[1] + BORDER + PAD + lh;
    if let Some(d) = &p.detail {
        let dst = style("transparent", LINE, 0.0, 0.0, DIM, 14.0, "400");
        b.push_text([cx, y + GAP, lw, dlh], d, &dst, rp, &format!("{prompt_key}>div.lists-prompt-detail[1]~t0"));
        y += GAP + dlh;
    }
    if p.kind == body::Kind::Users {
        let choices_key = format!("{prompt_key}>div.lists-person-choice-grid[0]");
        choice_grid(b, [cx, y + GAP, lw, CHOICE_H], p, people, &choices_key, rp, hits);
        y += GAP + CHOICE_H;
    }

    let by = y + GAP;
    let acts_key = format!("{prompt_key}>div.lists-prompt-actions[2]");
    let plain = style(CARD, LINE, 1.0, 14.0, FG, 15.0, "850");
    if p.kind == body::Kind::Users {
        // The picker's ONLY action is Cancel: a choice button IS the answer (`lists-people.js:99-104`).
        let cw = text_w(&p.cancel_label, rp);
        let cancel = [card[0] + card[2] - BORDER - PAD - cw, by, cw, ACT_H];
        let k = format!("{acts_key}>button.lists-prompt-cancel[0]");
        b.push_box(cancel, &plain, &k);
        run_center(b, cancel, &p.cancel_label, &plain, rp, &format!("{k}~t0"));
        hits.push(Hit::new(cancel, "cancel".into()));
        return;
    }
    let mut danger = style(CARD, LINE, 1.0, 14.0, FG, 15.0, "850");
    danger.border_color = [(); 4].map(|_| "rgba(255, 170, 138, 0.58)".to_string());
    danger.background_color = "rgba(255, 170, 138, 0.10)".into();
    let apply_label = p.confirm.clone().unwrap_or_default();
    let aw = text_w(&apply_label, rp);
    let cw = text_w(&p.cancel_label, rp);
    let apply = [card[0] + card[2] - BORDER - PAD - aw, by, aw, ACT_H];
    let cancel = [apply[0] - GAP - cw, by, cw, ACT_H];
    let cancel_key = format!("{acts_key}>button.lists-prompt-cancel[0]");
    b.push_box(cancel, &plain, &cancel_key);
    run_center(b, cancel, &p.cancel_label, &plain, rp, &format!("{cancel_key}~t0"));
    let apply_key = format!("{acts_key}>button.lists-prompt-delete[1]");
    b.push_box(apply, &danger, &apply_key);
    run_center(b, apply, &apply_label, &danger, rp, &format!("{apply_key}~t0"));
    hits.push(Hit::new(cancel, "cancel".into()));
    hits.push(Hit::new(apply, "save".into()));
}

/// `.lists-person-choice{min-height:42px;min-width:110px;padding:0 13px}` in a wrapping flex row;
/// `Anyone` first, then every active person (`lists-people.js:99-101`). The chosen pill carries
/// `.on` (accent border + text).
#[allow(clippy::too_many_arguments)]
fn choice_grid(b: &mut Builder, r: [f64; 4], p: &Prompt, people: &[Person], key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) {
    let mut x = r[0];
    let mut entries: Vec<(String, String)> = vec![("Anyone".into(), String::new())];
    for person in people {
        entries.push((person.name.clone(), person.id.clone()));
    }
    for (label, id) in entries {
        let w = (rp.measure_cached(&label, "Libre Franklin", 800, 13.0, 0.0).width as f64 + 2.0 * 13.0 + 2.0).max(CHOICE_MIN_W);
        if x + w > r[0] + r[2] && x > r[0] {
            break; // one row only: the panel's 560 px cap holds five pills, and a wrap would grow `h`
        }
        let on = p.selected == id;
        let mut st = style(CARD, LINE, 1.0, 999.0, FG, 13.0, "800");
        if on {
            st.border_color = [(); 4].map(|_| ACCENT.to_string());
            st.color = ACCENT.into();
        }
        let k = format!("{key}>button.lists-person-choice[{id}]");
        b.push_box([x, r[1], w, r[3]], &st, &k);
        run_center(b, [x, r[1], w, r[3]], &label, &st, rp, &format!("{k}~t0"));
        hits.push(Hit::new([x, r[1], w, r[3]], if id.is_empty() { "pchoose:".to_string() } else { format!("pchoose:{id}") }));
        x += w + CHOICE_GAP;
    }
}

/// `.lists-prompt-delete`/`.lists-prompt-cancel` have `min-width:120px` but `white-space` is the
/// default `normal`, so a long label widens the button (the text is one line here).
fn text_w(label: &str, rp: &mut Replay) -> f64 {
    // `.lists-prompt-save/.lists-prompt-cancel/.lists-prompt-delete` declare NO padding (the global
    // `*{padding:0}` reset stands) — only `min-width:120px`, so the button is `max(120, text + 2 px
    // border)` and the label is centred in it.
    (rp.measure_cached(label, "Libre Franklin", 850, 15.0, 0.0).width as f64 + 2.0).max(ACT_MIN_W)
}
