//! `key_dispatch` — the hardware keydown dispatch table for the native kiosk (T4 D2).
//!
//! Given the focused surface / open-overlay state and one `KeyEvent`, it returns the
//! actions 1.5.26 would take, in the order its listeners produce them, plus
//! `prevent_default` / `stop_propagation` — exactly as the 17 live listeners' phase,
//! registration order and guards decide. It performs nothing: each action is a request
//! for the surface layer to carry out.
//!
//! DOM semantics reproduced here (all recorded by `tools/recorder/record_keydown.mjs`,
//! fixture `tests/fixtures/keydown_k0.json`):
//! * three passes — document **capture**, the **target** element, document **bubble** —
//!   each in listener registration order (`AppState::live`);
//! * `passive:true` listeners (popup-overlays, display-sleep, `#radarfull`) can never
//!   prevent the default;
//! * **no 1.5.26 listener calls `stopPropagation()`**, so one Escape can (and does) act
//!   on every open surface — see the K1/K3/K13 rows;
//! * dynamic listeners (Lists prompt/picker, PIN keypad, app shells) sit after the static
//!   bundle listeners in registration order, which is why the keypad/prompt capture
//!   handlers run before the bubble-phase shells;
//! * no handler inspects `repeat`, `code`, or modifiers except `control_terminal`.
pub use super::keys::{Key, KeyEvent};
pub use super::key_state::{AppState, Focus, House, Household, Prompt, Target};
use super::key_surfaces as surf;

/// One live listener slot, named by the surface it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surf {
    OverlayIdle,
    DisplayWake,
    ListsPicker,
    ListsPrompt,
    PinKeypad,
    RadarIdle,
    MapSearch,
    EventMapRow,
    HealthPill,
    ListsShell,
    FamilyBoard,
    Maintenance,
    Routines,
    ChoreWheel,
    Chalkboard,
    RadarClose,
    FitSheet,
    ControlTerminal,
    AppLauncher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Capture,
    Target,
    Bubble,
}

impl Surf {
    pub fn phase(self) -> Phase {
        match self {
            Surf::OverlayIdle | Surf::DisplayWake | Surf::ListsPicker | Surf::ListsPrompt | Surf::PinKeypad => Phase::Capture,
            Surf::RadarIdle | Surf::MapSearch | Surf::EventMapRow | Surf::HealthPill => Phase::Target,
            _ => Phase::Bubble,
        }
    }
    /// Fixture name → listener slot (`radar` covers both of that file's listeners).
    pub fn from_fixture(name: &str) -> Vec<Surf> {
        match name {
            "popup_overlay_idle" => vec![Surf::OverlayIdle],
            "display_sleep_wake" => vec![Surf::DisplayWake],
            "lists_prompt" => vec![Surf::ListsPrompt],
            "lists_person_picker" => vec![Surf::ListsPicker],
            "pin_keypad" => vec![Surf::PinKeypad],
            "radar" => vec![Surf::RadarIdle, Surf::RadarClose],
            "map_search" => vec![Surf::MapSearch],
            "event_map_row" => vec![Surf::EventMapRow],
            "health_pill" => vec![Surf::HealthPill],
            "lists_shell" => vec![Surf::ListsShell],
            "familyboard" => vec![Surf::FamilyBoard],
            "maintenance" => vec![Surf::Maintenance],
            "routines" => vec![Surf::Routines],
            "chorewheel" => vec![Surf::ChoreWheel],
            "chalkboard" => vec![Surf::Chalkboard],
            "fit_sheet" => vec![Surf::FitSheet],
            "control_terminal" => vec![Surf::ControlTerminal],
            "app_launcher" => vec![Surf::AppLauncher],
            _ => vec![],
        }
    }
    /// `prompt_open` is the shared `LISTS_STATE.prompt` as seen when this listener runs.
    fn listen(self, s: &AppState, ev: &KeyEvent, prompt_open: bool) -> Option<Hit> {
        match self {
            Surf::OverlayIdle => surf::overlay_idle(s, ev),
            Surf::DisplayWake => surf::display_sleep_wake(s, ev),
            Surf::ListsPicker => surf::lists_picker(s, ev),
            Surf::ListsPrompt => surf::lists_prompt(s, ev),
            Surf::PinKeypad => surf::pin_keypad(s, ev),
            Surf::RadarIdle => surf::radar_idle(s, ev),
            Surf::MapSearch => surf::map_search(s, ev),
            Surf::EventMapRow => surf::event_map_row(s, ev),
            Surf::HealthPill => surf::health_pill(s, ev),
            Surf::ListsShell => surf::lists_shell(s, ev, prompt_open),
            Surf::FamilyBoard | Surf::Maintenance | Surf::Routines | Surf::ChoreWheel => surf::household(s, ev, self.household().unwrap()),
            Surf::Chalkboard => surf::chalkboard(s, ev),
            Surf::RadarClose => surf::radar_close(s, ev),
            Surf::FitSheet => surf::fit_sheet(s, ev),
            Surf::ControlTerminal => surf::control_terminal(s, ev),
            Surf::AppLauncher => surf::app_launcher(s, ev),
        }
    }
    fn household(self) -> Option<Household> {
        match self {
            Surf::FamilyBoard => Some(Household::FamilyBoard),
            Surf::Maintenance => Some(Household::Maintenance),
            Surf::Routines => Some(Household::Routines),
            Surf::ChoreWheel => Some(Household::ChoreWheel),
            _ => None,
        }
    }
    /// 1.5.26 never marks these capture listeners `passive` except the two idle hooks and
    /// the radar root hook; passivity decides whether `preventDefault()` counts.
    pub fn passive(self) -> bool {
        matches!(self, Surf::OverlayIdle | Surf::DisplayWake | Surf::RadarIdle)
    }
    /// The listeners that CLOSE or resolve a surface on `Escape` (Q45/Q46, DELIBERATE DELTA).
    /// The passive idle hooks, the display-wake hook and Ctrl+Alt+T are not in this set.
    pub fn closes_on_escape(self) -> bool {
        matches!(
            self,
            Surf::ListsPicker
                | Surf::ListsPrompt
                | Surf::PinKeypad
                | Surf::ListsShell
                | Surf::FamilyBoard
                | Surf::Maintenance
                | Surf::Routines
                | Surf::ChoreWheel
                | Surf::Chalkboard
                | Surf::RadarClose
                | Surf::FitSheet
                | Surf::AppLauncher
        )
    }
}

/// Q45/Q46 (owner D51, DELIBERATE DELTA): the ONE surface an `Escape` acts on — the topmost
/// open one. 1.5.26 has no `stopPropagation()`, so one press closed every open surface at once
/// (Lists prompt AND the Lists app, the PIN keypad AND its app, …). Natively the surfaces stack
/// (the keypad and the prompt are body/`.lists-prompt` modals above the shell; the shell is above
/// the dashboard overlays), and only one of each may be open at a time, so this order is total.
///
/// `None` = nothing is open; `Escape` then reaches no listener (the dashboard has no binding).
pub fn escape_owner(s: &AppState) -> Option<Surf> {
    if s.pin_open {
        return Some(Surf::PinKeypad); // appended to <body>: above every shell and modal
    }
    if s.prompt.is_some() {
        return Some(Surf::ListsPrompt); // `.lists-prompt` over `#lists`
    }
    if s.picker_open {
        return Some(Surf::ListsPicker); // `.lists-prompt` person picker, same layer
    }
    // Exactly one app shell is open at a time (one slot); the order below is the registry order.
    for (open, surf) in [
        (s.family_open, Surf::FamilyBoard),
        (s.maintenance_open, Surf::Maintenance),
        (s.routines_open, Surf::Routines),
        (s.chore_open, Surf::ChoreWheel),
        (s.lists_open, Surf::ListsShell),
    ] {
        if open {
            return Some(surf);
        }
    }
    // Dashboard overlays: also one slot, so one of these at most.
    for (open, surf) in [
        (s.chalkboard_open, Surf::Chalkboard),
        (s.radar_open, Surf::RadarClose),
        (s.launcher_open, Surf::AppLauncher),
        (s.fit_open, Surf::FitSheet),
    ] {
        if open {
            return Some(surf);
        }
    }
    None
}

/// What a listener asks the app to do. `token()` renders the observable effect exactly as
/// the recorder named it, which is what the table test compares against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    HideOsk,
    ReRender,
    CloseListsApp,
    CloseApp,
    CloseChalkboard,
    ChalkboardResolveConfirm,
    CloseRadar,
    RadarIdle,
    CloseAppLauncher,
    CloseFitSheet,
    ResolvePrompt(String),
    ResolveConfirm(bool),
    ResolvePicker,
    PinAppend { digit: u8, display: usize },
    PinErase { display: usize },
    PinNotice(String),
    PinCommit(String),
    PinClose,
    MapSearchRun,
    ControlOpenFlow,
    ControlTerminal,
    ControlMsg(String),
    RoveFocus(usize),
    RoveClick(usize),
    HealthSilencePopup,
    OverlayIdleArm,
    MapFullIdle,
    DisplayWake,
    DisplayWakeRequest,
    TextEdit(TextEditKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEditKind {
    Left,
    Right,
    LineStart,
    LineEnd,
    ForwardDelete,
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Action {
    /// The recorder's observation name (fixture `actions[]`).
    pub fn token(&self) -> String {
        use Action::*;
        match self {
            HideOsk => "HideOsk".into(),
            ReRender => "Render".into(),
            CloseListsApp => "CloseLists".into(),
            CloseApp => "CloseApp".into(),
            CloseChalkboard => "CloseBoard".into(),
            ChalkboardResolveConfirm => "ResolveConfirm(false)".into(),
            CloseRadar => "CloseRadar".into(),
            RadarIdle => "RadarIdle".into(),
            CloseAppLauncher => "CloseLauncher".into(),
            CloseFitSheet => "CloseFitSheet".into(),
            ResolvePrompt(v) => format!("Resolve({})", json_str(v)),
            ResolveConfirm(b) => format!("Resolve({})", b),
            ResolvePicker => "Resolve".into(),
            PinAppend { display, .. } | PinErase { display } => format!("Draw({})", display),
            PinNotice(t) => format!("PinNotice({})", json_str(t)),
            PinCommit(v) => format!("Commit({})", json_str(v)),
            PinClose => "CloseKeypad".into(),
            MapSearchRun => "RunSearch".into(),
            ControlOpenFlow => "LazyOpenCtrl".into(),
            ControlTerminal => "OpenTerminal".into(),
            ControlMsg(m) => format!("Msg({})", json_str(m)),
            RoveFocus(i) => format!("Focus:b{}", i),
            RoveClick(i) => format!("Click:b{}", i),
            HealthSilencePopup => "OpenSilencePopup".into(),
            OverlayIdleArm => "OverlayIdle".into(),
            MapFullIdle => "MapFullIdle".into(),
            DisplayWake => "SetAwake({\"override\":true,\"reconcile\":true})".into(),
            DisplayWakeRequest => "RequestWake".into(),
            TextEdit(k) => format!("TextEdit({})", match k {
                TextEditKind::Left => "Left",
                TextEditKind::Right => "Right",
                TextEditKind::LineStart => "LineStart",
                TextEditKind::LineEnd => "LineEnd",
                TextEditKind::ForwardDelete => "ForwardDelete",
            }),
        }
    }
}

/// What one listener decided.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hit {
    pub actions: Vec<Action>,
    pub prevent_default: bool,
    pub stop_propagation: bool,
}

/// The merged decision for one keydown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub actions: Vec<Action>,
    pub prevent_default: bool,
    pub stop_propagation: bool,
    /// Surfaces whose listener actually ran (registration + phase order).
    pub hits: Vec<Surf>,
    /// The PIN keypad's value/notice after the key — the one piece of state the keydown
    /// layer owns outright (the keypad is not the OSK; K0 §5 row 9).
    pub pin: Option<(String, String)>,
    /// `++DISPLAY_SLEEP_REQUEST_SERIAL` bumps (`settings-display-sleep.js:91`).
    pub wake_bumps: u32,
    /// True when the prompt/modal was dismissed by this key (its capture handler ran).
    pub prompt_closed: bool,
}


/// Resolve one keydown against the live surfaces. `AppState::live` is the registration
/// order (the recorder's `live` list); phases are walked capture → target → bubble.
pub fn dispatch(s: &AppState, ev: &KeyEvent) -> Outcome {
    let mut o = Outcome { actions: vec![], prevent_default: false, stop_propagation: false, hits: vec![], pin: None, wake_bumps: 0, prompt_closed: false };
    let mut prompt_open = s.prompt.is_some();
    // Q45/Q46 (DELIBERATE DELTA, owner D51): `Escape` acts on the TOP surface only. Every other
    // Escape-closing listener is skipped, so the key cannot also close what sits underneath it.
    let escape_top = if ev.key == Key::Escape { escape_owner(s) } else { None };
    for phase in [Phase::Capture, Phase::Target, Phase::Bubble] {
        for lf in &s.live {
            if lf.phase() != phase || o.stop_propagation {
                continue;
            }
            if escape_top.is_some() && lf.closes_on_escape() && Some(*lf) != escape_top {
                continue;
            }
            o.hits.push(*lf);
            if let Some(hit) = lf.listen(s, ev, prompt_open) {
                // Shared-module state: the Lists prompt/modal and the Lists shell read the
                // same `LISTS_STATE`, and dismissing the prompt nulls it right there
                // (lists-actions.js:64-72). Nothing else in the file mutates visible state
                // inside one keydown (each app re-reads `state.confirm` etc. per keypress).
                if hit.actions.iter().any(|a| matches!(a, Action::ResolvePrompt(_) | Action::ResolveConfirm(_))) {
                    prompt_open = false;
                }
                for a in hit.actions {
                    o.actions.push(a);
                }
                if hit.stop_propagation {
                    o.stop_propagation = true;
                }
                if hit.prevent_default && !lf.passive() {
                    o.prevent_default = true;
                }
            }
        }
    }
    // D37 (Q7): hardware Left/Right/Home/End/Delete on a non-readOnly field. Not a
    // 1.5.26 listener — recorded rows show nothing consumed these keys and the default
    // was never prevented, so route only when no live listener consumed the key.
    if !o.prevent_default
        && let Some(hit) = surf::text_edit(s, ev) {
            o.actions.extend(hit.actions);
        }
    if s.pin_open {
        o.pin = Some(pin_state_after(s, &o.actions));
    }
    o.wake_bumps = o.actions.iter().filter(|a| **a == Action::DisplayWake).count() as u32;
    o.prompt_closed = o.actions.iter().any(|a| matches!(a, Action::ResolvePrompt(_) | Action::ResolveConfirm(_)));
    o
}

/// The keypad's post-key value/notice, mirroring the real `appendDigit`/`erase` guards
/// (`control-people-pin-keypad.js:67-88`) — the recorder executed that same code.
pub fn pin_state_after(s: &AppState, actions: &[Action]) -> (String, String) {
    let mut value = s.pin_value.clone();
    for a in actions {
        match a {
            Action::PinAppend { digit, .. } => value.push((b'0' + digit) as char),
            Action::PinErase { .. } => {
                value.pop();
            }
            _ => {}
        }
    }
    let notice = actions
        .iter()
        .find_map(|a| match a {
            Action::PinNotice(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_default();
    (value, notice)
}
