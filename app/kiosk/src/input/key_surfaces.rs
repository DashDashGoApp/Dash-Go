//! `key_surfaces` — the 17 live 1.5.26 `keydown` listeners as pure per-surface state
//! functions (T4 D2). Each mirrors ONE listener: it reads the focused surface / open
//! overlay state plus the `KeyEvent` and returns the actions that listener would take,
//! with whether that listener calls `preventDefault()`. No effects are performed here —
//! `key_dispatch::dispatch` sequences them in real DOM order and merges the result.
//!
//! Source map (app-relative 1.5.26 → Rust fn):
//!   js/lists-actions.js:99-102,:113 (capture)      → `lists_prompt` (text prompt)
//!   js/lists-actions.js:139,:143 (capture)         → `lists_prompt` (confirm modal arm)
//!   js/lists-actions.js:337-342 (bubble)           → `lists_shell`
//!   js/lists-people.js:77-78 (capture)             → `lists_picker`
//!   family-board.js:171 / maintenance.js:189 / routines.js:67 / chore-wheel.js:280
//!                                                  → `household` (cascade differs per app)
//!   js/control-people-pin-keypad.js:103-110 (cap.) → `pin_keypad`
//!   js/radar-overlay.js:225 (element, passive)     → `radar_idle`
//!   js/radar-overlay.js:226 (bubble)               → `radar_close`
//!   js/app-launcher.js:366-370 (bubble)            → `app_launcher`
//!   js/dashboard-fit.js:295-298 (bubble)           → `fit_sheet`
//!   js/popup-overlays.js:41 (capture, passive)     → `overlay_idle`
//!   js/settings-display-sleep.js:101 (cap., passive)→ `display_sleep_wake`
//!   js/map-interactive.js:157 (`#mapsearch`)       → `map_search`
//!   js/event-maps.js:40-52 (radio row)             → `event_map_row`
//!   js/health-warning-actions.js:129-133 (pill)    → `health_pill`
//!   js/chalkboard.js:57 (bubble)                   → `chalkboard`
//!   js/control-lazy-loader.js:97 (bubble)          → `control_terminal`
use super::key_dispatch::{AppState, Focus, Hit, Household, Key, KeyEvent, Prompt, Target};
use super::keys;

pub const PIN_MAX: usize = 8;
pub const PIN_NOTICE_MAX: &str = "A personal inbox PIN can have at most 8 digits.";
pub const PIN_NOTICE_RANGE: &str = "Enter 4–8 digits, or tap Cancel.";
pub const TERMINAL_LOCK_MSG: &str = "Unlock Dashboard Control, then tap Open terminal.";

fn h<const N: usize>(a: [super::key_dispatch::Action; N], pd: bool) -> Option<Hit> {
    Some(Hit { actions: a.iter().cloned().collect(), prevent_default: pd, ..Hit::default() })
}

/// `js/lists-actions.js:99-102` + `:139`. Capture phase, live only while the prompt/modal
/// is open. Enter saves, Escape restores — and both route through `clearListsPrompt`
/// (:64-72), which calls `hideOSK()` (so F5, D25, is already honoured on this leg).
/// No modifier guard, no repeat guard, and no `stopPropagation()` — see K1/K13.
pub fn lists_prompt(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    match s.prompt.as_ref()? {
        Prompt::Text { value, initial } => match ev.key {
            Key::Enter => h([super::key_dispatch::Action::HideOsk, super::key_dispatch::Action::ResolvePrompt(value.clone())], true),
            Key::Escape => h([super::key_dispatch::Action::HideOsk, super::key_dispatch::Action::ResolvePrompt(initial.clone())], true),
            _ => None,
        },
        Prompt::Confirm => match ev.key {
            Key::Escape => h([super::key_dispatch::Action::HideOsk, super::key_dispatch::Action::ResolveConfirm(false)], true),
            Key::Enter => h([super::key_dispatch::Action::HideOsk, super::key_dispatch::Action::ResolveConfirm(true)], true),
            _ => None,
        },
    }
}

/// `js/lists-people.js:77-78`. Capture, person picker only: Escape cancels.
pub fn lists_picker(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    if !s.picker_open || ev.key != Key::Escape {
        return None;
    }
    h([super::key_dispatch::Action::ResolvePicker], true)
}

/// `js/lists-actions.js:337-342`. Bubble on document; guard is `Escape && open &&
/// !LISTS_STATE.prompt`. `prompt_open` is the prompt state **at the moment this listener
/// runs**, not at keydown time: `prompt` and `shell` are the same module, and the prompt's
/// capture handler clears `LISTS_STATE` synchronously (lists-actions.js:64-72) without
/// `stopPropagation()`, so one Escape resolves the prompt AND closes Lists (K1/K13).
pub fn lists_shell(s: &AppState, ev: &KeyEvent, prompt_open: bool) -> Option<Hit> {
    if ev.key != Key::Escape || !s.lists_open || prompt_open {
        return None;
    }
    h([super::key_dispatch::Action::CloseListsApp], true)
}

/// The household-app Escape cascade. The arms differ in 1.5.26 and are reproduced
/// exactly: family-board has a third arm for the inbox prompt/draft/confirm, and
/// **chore-wheel has no form arm at all** — an open chore form is not cleared first
/// (K0 §5 row 8; recorded `chorewheel_escape_form` still shows `form=true` afterwards).
pub fn household(s: &AppState, ev: &KeyEvent, app: Household) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if ev.key != Key::Escape {
        return None;
    }
    let st = s.house(app);
    if !s.house_open(app) {
        return None;
    }
    if st.confirm {
        return h([ReRender], true);
    }
    if app.has_form_arm() && st.form {
        return h([HideOsk, ReRender], true);
    }
    if app.has_inbox_arm() && (st.inbox_prompt || st.inbox_draft || st.inbox_confirm) {
        return h([HideOsk, ReRender], true);
    }
    h([CloseApp], true)
}

/// `ui/chalkboard.js:57`. Escape resolves an open clear-all confirm, else closes the board.
pub fn chalkboard(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if ev.key != Key::Escape || !s.chalkboard_open {
        return None;
    }
    if s.chalkboard_clear_confirm {
        return h([ChalkboardResolveConfirm], true);
    }
    h([CloseChalkboard], true)
}

/// `js/control-people-pin-keypad.js:103-110` (+ the real `appendDigit`/`erase`/`submit`
/// at :67-88, whose guards the recorder executed). Capture, live while the keypad is open;
/// the first arm is the `PEOPLE_INBOX_PIN_KEYPAD !== state` staleness guard, modelled by
/// `pin_open` (a keypad that was replaced/closed stops handling). Digits append with NO
/// modifier guard in 1.5.26 (`/^\d$/.test(event.key)` only) — Q47 (owner D51, DELIBERATE
/// DELTA) adds one: a digit chorded with Shift/Ctrl/Alt/Meta belongs to the chord, not to a
/// secret, so it is ignored here (the pad then never sees a Shift+digit or a Ctrl+Alt+digit).
pub fn pin_keypad(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if !s.pin_open {
        return None;
    }
    if let Some(d) = ev.key.digit() {
        if ev.shift || ev.ctrl || ev.alt || ev.meta {
            return None; // Q47: no modifier chord may type into a PIN field
        }
        if s.pin_value.len() >= PIN_MAX {
            return h([PinNotice(PIN_NOTICE_MAX.to_string())], true);
        }
        return h([PinAppend { display: s.pin_value.len() + 1, digit: d }], true);
    }
    match ev.key {
        Key::Backspace => h([PinErase { display: s.pin_value.len().saturating_sub(1) }], true),
        Key::Enter => {
            let ok = (4..=PIN_MAX).contains(&s.pin_value.len());
            if ok {
                return h([PinClose, PinCommit(s.pin_value.clone())], true);
            }
            h([PinNotice(PIN_NOTICE_RANGE.to_string())], true)
        }
        Key::Escape => h([PinClose], true),
        _ => None,
    }
}

/// `js/radar-overlay.js:225` — `#radarfull`, ANY key, `passive:true` (can never prevent
/// the default), idle-timer note only.
pub fn radar_idle(s: &AppState, _ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if s.target != Target::RadarRoot || !s.radar_open {
        return None;
    }
    h([RadarIdle], false)
}

/// `js/radar-overlay.js:226` — document bubble, Escape closes radar.
pub fn radar_close(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if ev.key != Key::Escape || !s.radar_open {
        return None;
    }
    h([CloseRadar], true)
}

/// `js/app-launcher.js:366-370`.
pub fn app_launcher(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if ev.key != Key::Escape || !s.launcher_open {
        return None;
    }
    h([CloseAppLauncher], true)
}

/// `js/dashboard-fit.js:295-298`.
pub fn fit_sheet(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if ev.key != Key::Escape || !s.fit_open {
        return None;
    }
    h([CloseFitSheet], true)
}

/// `js/popup-overlays.js:41` — capture, `passive:true`, any key. Delegates to the
/// map-fullscreen idle hook when the map overlay owns the idle timer.
pub fn overlay_idle(s: &AppState, _ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if s.map_full_open {
        return h([MapFullIdle], false);
    }
    if s.overlay_open {
        return h([OverlayIdleArm], false);
    }
    None
}

/// `js/settings-display-sleep.js:101` → `noteDisplayWakeInteraction` (:88-96), capture,
/// `passive:true`. The guard is inside the hook: only a sleeping screen (or one whose
/// screen-off is still pending) reconciles, and a pending `off` also re-requests wake
/// because the touch can race the async screen-off command.
pub fn display_sleep_wake(s: &AppState, _ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    // T6-wire: the live machine state arrives through `key_state::sleep_mirror` (the frame loop
    // owns the display-sleep machine; `AppState` is built per keydown), so both are consulted.
    let (mirror_sleeping, mirror_pending_off) = super::key_state::sleep_mirror::get();
    let (sleeping, pending_off) = (s.sleeping || mirror_sleeping, s.sleep_pending_off || mirror_pending_off);
    if !sleeping && !pending_off {
        return None;
    }
    if pending_off {
        return h([DisplayWake, DisplayWakeRequest], false);
    }
    h([DisplayWake], false)
}

/// `js/map-interactive.js:157` — `#mapsearch` only. Enter runs the search and, unlike
/// every overlay handler, does **not** call `preventDefault()`. The field is readOnly, so
/// physical typing does nothing here (typing is the map OSK's job, D1).
pub fn map_search(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if s.target != Target::MapSearch || ev.key != Key::Enter {
        return None;
    }
    h([MapSearchRun], false)
}

/// `js/event-maps.js:40-52` — roving radio row: arrows wrap, Home/End clamp, and the new
/// button is both focused AND clicked. If nothing in the row has focus, `current` is 0.
/// `row_active` = -1 models `document.activeElement` not being in the row.
pub fn event_map_row(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if s.target != Target::EventMapRow || s.row_count == 0 {
        return None;
    }
    let n = s.row_count as i32;
    let current = if s.row_active < 0 { 0 } else { s.row_active };
    let next = match ev.key {
        Key::ArrowLeft | Key::ArrowUp => (current + n - 1) % n,
        Key::ArrowRight | Key::ArrowDown => (current + 1) % n,
        Key::Home => 0,
        Key::End => n - 1,
        _ => return None,
    };
    h([RoveFocus(next as usize), RoveClick(next as usize)], true)
}

/// `js/health-warning-actions.js:129-133` — the stale-warning pill: Enter or Space opens
/// the silence popup, but only while the pill is visible.
pub fn health_pill(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if s.target != Target::HealthPill || s.pill_hidden {
        return None;
    }
    if ev.key != Key::Enter && ev.key != keys::Key::Space {
        return None;
    }
    h([HealthSilencePopup], true)
}

/// `js/control-lazy-loader.js:97` — the ONLY modifier guard in the file: Ctrl+Alt+T, with
/// `key` lowercased (so Ctrl+Alt+Shift+T fired too — Q47, DELIBERATE DELTA, closes that:
/// Shift/Ctrl+Alt+Shift+T is a different chord and must not open a terminal). `preventDefault()`
/// runs before the loader promise resolves; when Control is locked with no token the user gets
/// the unlock message instead of the terminal. Kiosk parity: the native launcher must not
/// swallow this chord (kiosk.sh intercepts it first, plan §T7).
pub fn control_terminal(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    let is_t = matches!(&ev.key, Key::Char(c) if c.eq_ignore_ascii_case(&'t')) || matches!(&ev.key, Key::Other(s) if s.eq_ignore_ascii_case("t"));
    if !ev.ctrl || !ev.alt || ev.shift || ev.meta || !is_t {
        return None;
    }
    if s.ctrl_locked && !s.ctrl_token {
        return h([ControlOpenFlow, ControlMsg(TERMINAL_LOCK_MSG.to_string())], true);
    }
    h([ControlOpenFlow, ControlTerminal], true)
}

/// D37 (Q7) routing: Left/Right/Home/End/Delete on a field that is NOT readOnly. 1.5.26
/// has no handler for these, so the recorded rows prove no listener consumes them and the
/// default is never prevented (the browser edits natively); in the native kiosk they are
/// routed to a text-edit action that D8/D9 will implement. readOnly fields (OSK target,
/// `#mapsearch`) get nothing: physical typing does nothing there (K0 §5 hardware facts).
pub fn text_edit(s: &AppState, ev: &KeyEvent) -> Option<Hit> {
    use super::key_dispatch::Action::*;
    if !keys::Key::is_edit_key(&ev.key) {
        return None;
    }
    match s.focus {
        // Only the NOT-readOnly fields edit natively: the Lists prompt input and the
        // OSK target are `oskInput` (readOnly) and `#mapsearch` is readOnly, so physical
        // caret keys do nothing there (K0 §5 hardware facts).
        Focus::HouseholdField => {}
        Focus::ListsPromptField | Focus::ReadOnlyField | Focus::Nothing => return None,
    }
    let kind = match ev.key {
        Key::ArrowLeft => super::key_dispatch::TextEditKind::Left,
        Key::ArrowRight => super::key_dispatch::TextEditKind::Right,
        Key::Home => super::key_dispatch::TextEditKind::LineStart,
        Key::End => super::key_dispatch::TextEditKind::LineEnd,
        Key::Delete => super::key_dispatch::TextEditKind::ForwardDelete,
        _ => return None,
    };
    h([TextEdit(kind)], false)
}
