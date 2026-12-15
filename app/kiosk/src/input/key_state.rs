//! `key_state` — the state a hardware keydown is resolved against (T4 D2): the per-app
//! cascade flags, the prompt/picker/keypad state, the open-overlay flags, the focused
//! element and the focus kind (D37 Q7 routing). Pure data: the guards that read it live in
//! `key_surfaces`, the ordering rules in `key_dispatch`.
use super::key_dispatch::Surf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct House {
    pub confirm: bool,
    pub form: bool,
    pub inbox_prompt: bool,
    pub inbox_draft: bool,
    pub inbox_confirm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Household {
    FamilyBoard,
    Maintenance,
    Routines,
    ChoreWheel,
}

impl Household {
    /// chore-wheel has no form arm (K0 §5 row 8); the other three clear the form first.
    pub fn has_form_arm(self) -> bool {
        !matches!(self, Household::ChoreWheel)
    }
    /// Only family-board has the inbox prompt/draft/confirm arm (K0 §5 row 5).
    pub fn has_inbox_arm(self) -> bool {
        matches!(self, Household::FamilyBoard)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prompt {
    Text { value: String, initial: String },
    Confirm,
}

/// Which element the keydown targets (the recorder's `target`), i.e. which target-phase
/// listener can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Document,
    RadarRoot,
    MapSearch,
    EventMapRow,
    HealthPill,
}

/// Which field has focus, for the D37 (Q7) text-edit routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    Nothing,
    /// A household-app field or the managed-schedule date: NOT readOnly, so physical keys
    /// edit natively (1.5.26) — these get the routed text-edit actions.
    HouseholdField,
    /// The Lists prompt input: an `oskInput`, i.e. readOnly (no native caret either).
    #[default]
    ListsPromptField,
    /// The map search field / OSK target: readOnly.
    ReadOnlyField,
}

/// The focused-surface / open-overlay state a keydown is resolved against.
#[derive(Debug, Clone)]
pub struct AppState {
    pub live: Vec<Surf>,
    pub lists_open: bool,
    pub prompt: Option<Prompt>,
    pub picker_open: bool,
    pub family_open: bool,
    pub maintenance_open: bool,
    pub routines_open: bool,
    pub chore_open: bool,
    pub family: House,
    pub maintenance: House,
    pub routines: House,
    pub chore: House,
    pub chalkboard_open: bool,
    pub chalkboard_clear_confirm: bool,
    pub pin_open: bool,
    pub pin_value: String,
    pub pin_notice: String,
    pub radar_open: bool,
    pub launcher_open: bool,
    pub fit_open: bool,
    pub overlay_open: bool,
    pub map_full_open: bool,
    pub sleeping: bool,
    pub sleep_pending_off: bool,
    pub ctrl_locked: bool,
    pub ctrl_token: bool,
    pub row_count: usize,
    pub row_active: i32,
    pub pill_hidden: bool,
    pub target: Target,
    pub focus: Focus,
}

impl Default for AppState {
    fn default() -> AppState {
        AppState {
            live: vec![],
            lists_open: false,
            prompt: None,
            picker_open: false,
            family_open: false,
            maintenance_open: false,
            routines_open: false,
            chore_open: false,
            family: House::default(),
            maintenance: House::default(),
            routines: House::default(),
            chore: House::default(),
            chalkboard_open: false,
            chalkboard_clear_confirm: false,
            pin_open: false,
            pin_value: String::new(),
            pin_notice: String::new(),
            radar_open: false,
            launcher_open: false,
            fit_open: false,
            overlay_open: false,
            map_full_open: false,
            sleeping: false,
            sleep_pending_off: false,
            ctrl_locked: false,
            ctrl_token: false,
            row_count: 0,
            row_active: -1,
            pill_hidden: false,
            target: Target::Document,
            focus: Focus::Nothing,
        }
    }
}

/// The LIVE display-sleep mirror (T6-wire). `AppState` is built per keydown by whoever owns the
/// key path; the frame loop owns the display-sleep machine instead, so the machine publishes
/// `DISPLAY_SLEEPING` / `DISPLAY_SLEEP_PENDING=="off"` (`settings-display-sleep.js:11-12`) here and
/// `key_surfaces::display_sleep_wake` reads both this mirror and its own `AppState`.
pub mod sleep_mirror {
    use std::sync::atomic::{AtomicBool, Ordering};

    static SLEEPING: AtomicBool = AtomicBool::new(false);
    static PENDING_OFF: AtomicBool = AtomicBool::new(false);

    /// Publish the machine state (called once per loop wake by `kiosk::dsleep_wire`).
    pub fn set(sleeping: bool, pending_off: bool) {
        SLEEPING.store(sleeping, Ordering::Relaxed);
        PENDING_OFF.store(pending_off, Ordering::Relaxed);
    }

    /// `(sleeping, pending_off)` as last published.
    pub fn get() -> (bool, bool) {
        (SLEEPING.load(Ordering::Relaxed), PENDING_OFF.load(Ordering::Relaxed))
    }
}

impl AppState {
    pub fn house(&self, app: Household) -> House {
        match app {
            Household::FamilyBoard => self.family,
            Household::Maintenance => self.maintenance,
            Household::Routines => self.routines,
            Household::ChoreWheel => self.chore,
        }
    }
    pub fn house_open(&self, app: Household) -> bool {
        match app {
            Household::FamilyBoard => self.family_open,
            Household::Maintenance => self.maintenance_open,
            Household::Routines => self.routines_open,
            Household::ChoreWheel => self.chore_open,
        }
    }
}
