//! `drag` — the generic POINTER-DRAG tracker between a press and its release.
//!
//! The decode half ([`super::xevents`]) already turns XI2 events into [`InputEvent`]s: a real
//! touch arrives as `TouchBegin`/`TouchUpdate`/`TouchEnd` (one id for the whole sequence) and a
//! mouse as `PointerDown`/`PointerMove`/`PointerUp`. What nothing carried was the SEQUENCE: the
//! frame loop only ever asked "was this event a press?" ([`super::tap`], the scroll drag). This
//! tracker is the missing state: it remembers the press point and the touch id, and reports each
//! event as one step of a drag, with the event's own timestamp.
//!
//! Rules (WebKit's own event order, which 1.5.26's `mousedown`/`mousemove`/`mouseup` and
//! `touchstart`/`touchmove`/`touchend` listeners see — `chalkboard.js:88-90,84-87`):
//! * A press opens the drag. A second press while one is open is ignored (1.5.26's `if(cur)return`,
//!   `chalkboard.js:84,88`).
//! * Motion only counts while the drag is open. XI2 motion carries the last-pressed button in
//!   `detail`; the rig's decode passes `0` for master-pointer motion, so the tracker keys on "a
//!   drag is open", never on the button number of the move.
//! * The release closes it. A release for a DIFFERENT touch id than the open one is ignored
//!   (`touchFromList(ev.changedTouches, activeTouchId)`, `chalkboard.js:86`).
//! * `TouchBegin`/`PointerDown` while the other kind is open is ignored, so a touch device that
//!   also emulates a mouse (the emulated pointer is filtered upstream by `XI_POINTER_EMULATED`,
//!   `input::device`) can never open two drags.
//!
//! Pure: it takes events and returns [`Drag`] steps, so a test feeds a recorded stream with no X
//! server. The live wiring is `kiosk::app_input`.
use super::xevents::InputEvent;

/// One step of a drag: the point (screen px), the event's monotonic ms, and — for the press — the
/// input kind the step came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    Down { p: [f64; 2], t: u64, touch: bool },
    Move { p: [f64; 2], t: u64 },
    Up { p: [f64; 2], t: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Pointer,
    Touch(u32),
}

/// The drag state machine. `Default` = idle (no press in flight).
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    phase: Phase,
    down_at: [f64; 2],
    last: [f64; 2],
}


impl Tracker {
    pub fn new() -> Tracker { Tracker::default() }

    /// A drag is open (press seen, release not yet).
    pub fn active(&self) -> bool { self.phase != Phase::Idle }
    /// The press point of the open drag.
    pub fn down_at(&self) -> [f64; 2] { self.down_at }
    /// The last point reported while the drag was open.
    pub fn last(&self) -> [f64; 2] { self.last }

    /// One event → at most one drag step. Non-drag events (wheel, key) and motion with no press in
    /// flight return `None`, so a caller can hand every event over.
    pub fn feed(&mut self, ev: &InputEvent) -> Option<Drag> {
        match *ev {
            InputEvent::PointerDown { x, y, t_ms, .. } => {
                if self.phase != Phase::Idle { return None }
                self.open([x, y]);
                self.phase = Phase::Pointer;
                Some(Drag::Down { p: [x, y], t: t_ms, touch: false })
            }
            InputEvent::PointerMove { x, y, t_ms, .. } => {
                match self.phase {
                    Phase::Pointer => { self.last = [x, y]; Some(Drag::Move { p: [x, y], t: t_ms }) }
                    // A hover move (button 0, no press) is not a drag step.
                    _ => None,
                }
            }
            InputEvent::PointerUp { x, y, t_ms, .. } => {
                if self.phase != Phase::Pointer { return None }
                self.phase = Phase::Idle;
                Some(Drag::Up { p: [x, y], t: t_ms })
            }
            InputEvent::TouchBegin { id, x, y, t_ms } => {
                if self.phase != Phase::Idle { return None }
                self.open([x, y]);
                self.phase = Phase::Touch(id);
                Some(Drag::Down { p: [x, y], t: t_ms, touch: true })
            }
            InputEvent::TouchUpdate { id, x, y, t_ms } => {
                if self.phase != Phase::Touch(id) { return None }
                self.last = [x, y];
                Some(Drag::Move { p: [x, y], t: t_ms })
            }
            InputEvent::TouchEnd { id, .. } => {
                if self.phase != Phase::Touch(id) { return None }
                self.phase = Phase::Idle;
                // The end carries the lift point; WebKit's `changedTouches` point is the same one.
                let p = match *ev { InputEvent::TouchEnd { x, y, .. } => [x, y], _ => self.last };
                Some(Drag::Up { p, t: match *ev { InputEvent::TouchEnd { t_ms, .. } => t_ms, _ => 0 } })
            }
            InputEvent::Wheel { .. } | InputEvent::Key { .. } => None,
        }
    }

    /// Abandon the drag without a release (the surface closed mid-gesture).
    pub fn cancel(&mut self) { self.phase = Phase::Idle }

    fn open(&mut self, p: [f64; 2]) { self.down_at = p; self.last = p }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ptr(x: f64, y: f64, t: u64) -> InputEvent { InputEvent::PointerDown { button: 1, x, y, t_ms: t } }

    #[test]
    fn a_pointer_press_move_release_is_one_drag_with_timestamps() {
        let mut tr = Tracker::new();
        assert_eq!(tr.feed(&ptr(10.0, 20.0, 100)), Some(Drag::Down { p: [10.0, 20.0], t: 100, touch: false }));
        assert!(tr.active());
        assert_eq!(tr.feed(&InputEvent::PointerMove { button: 0, x: 22.0, y: 20.0, t_ms: 116 }), Some(Drag::Move { p: [22.0, 20.0], t: 116 }));
        assert_eq!(tr.feed(&InputEvent::PointerUp { button: 1, x: 30.0, y: 26.0, t_ms: 140 }), Some(Drag::Up { p: [30.0, 26.0], t: 140 }));
        assert!(!tr.active());
        // Motion after the release is hover, not a drag step.
        assert_eq!(tr.feed(&InputEvent::PointerMove { button: 0, x: 40.0, y: 40.0, t_ms: 150 }), None);
    }

    #[test]
    fn a_second_press_while_open_is_ignored() {
        let mut tr = Tracker::new();
        assert!(tr.feed(&ptr(1.0, 1.0, 1)).is_some());
        assert_eq!(tr.feed(&ptr(2.0, 2.0, 2)), None, "1.5.26 bails while a stroke is open");
    }

    #[test]
    fn a_touch_sequence_tracks_its_own_id_and_ignores_others() {
        let mut tr = Tracker::new();
        let d = tr.feed(&InputEvent::TouchBegin { id: 7, x: 5.0, y: 6.0, t_ms: 10 });
        assert_eq!(d, Some(Drag::Down { p: [5.0, 6.0], t: 10, touch: true }));
        assert_eq!(tr.feed(&InputEvent::TouchUpdate { id: 8, x: 9.0, y: 9.0, t_ms: 20 }), None);
        assert_eq!(tr.feed(&InputEvent::TouchUpdate { id: 7, x: 9.0, y: 9.0, t_ms: 21 }), Some(Drag::Move { p: [9.0, 9.0], t: 21 }));
        assert_eq!(tr.feed(&InputEvent::TouchEnd { id: 8, x: 0.0, y: 0.0, t_ms: 30 }), None);
        assert_eq!(tr.feed(&InputEvent::TouchEnd { id: 7, x: 12.0, y: 6.0, t_ms: 31 }), Some(Drag::Up { p: [12.0, 6.0], t: 31 }));
        assert!(!tr.active());
    }

    #[test]
    fn a_touch_press_does_not_also_open_a_pointer_drag() {
        let mut tr = Tracker::new();
        assert!(tr.feed(&InputEvent::TouchBegin { id: 1, x: 3.0, y: 3.0, t_ms: 1 }).is_some());
        assert_eq!(tr.feed(&ptr(3.0, 3.0, 2)), None);
        assert!(tr.active());
        tr.cancel();
        assert!(!tr.active());
    }

    #[test]
    fn wheel_and_key_are_not_drag_steps() {
        let mut tr = Tracker::new();
        assert_eq!(tr.feed(&InputEvent::Wheel { x: 1.0, y: 2.0, up: true }), None);
        assert_eq!(tr.feed(&InputEvent::Key { key: crate::input::keys::KeyEvent::synthetic("Escape"), down: true }), None);
    }
}
