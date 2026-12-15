//! F6 — `app-dialog.js` (`app/ui/js/app-dialog.js:1-19`), the tiny shared focus contract every
//! Dashboard app dialog uses. The app shells still own their open/close/Escape semantics; this only
//! keeps focus behaviour consistent on the touch-first kiosk, so the port is the two rules, not a
//! dialog:
//!
//! * `focusInitial(root, selector)` — one frame LATER, and only while `root` still carries `show`;
//!   the first element matching `selector` takes focus, if it can (`?.focus?.()`).
//! * `restoreFocus(prior, fallback)` — the fallback wins only when it is still CONNECTED and not
//!   `hidden`; otherwise the prior element (which may be nothing).
//!
//! A native surface has no DOM, so an element is an index into the caller's own focusable list and
//! the two predicates are booleans the caller reads off its own model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focusable {
    pub connected: bool,
    pub hidden: bool,
}

/// The element `focusInitial` would focus: the first candidate whose selector matches, and only
/// when the root is still showing (`app-dialog.js:9-14`).
pub fn focus_initial(shown: bool, matches: &[bool]) -> Option<usize> {
    if !shown {
        return None;
    }
    matches.iter().position(|m| *m)
}

/// The element `restoreFocus` would focus (`app-dialog.js:15-18`):
/// `fallback && fallback.isConnected && !fallback.hidden ? fallback : prior`.
pub fn restore_focus(prior: Option<usize>, fallback: Option<(usize, Focusable)>) -> Option<usize> {
    match fallback {
        Some((i, f)) if f.connected && !f.hidden => Some(i),
        _ => prior,
    }
}

#[cfg(test)]
mod tests {
    use super::{focus_initial, restore_focus, Focusable};

    #[test]
    fn initial_focus_needs_a_showing_root_and_a_match() {
        assert_eq!(focus_initial(true, &[false, true]), Some(1));
        assert_eq!(focus_initial(false, &[true]), None, "a closed dialog takes no focus");
        assert_eq!(focus_initial(true, &[false]), None);
    }

    #[test]
    fn restore_prefers_a_live_visible_fallback() {
        let live = Focusable { connected: true, hidden: false };
        assert_eq!(restore_focus(Some(0), Some((2, live))), Some(2));
        assert_eq!(restore_focus(None, None), None, "nothing to restore");
    }

    #[test]
    fn restore_falls_back_to_prior_when_the_fallback_is_gone_or_hidden() {
        let gone = Focusable { connected: false, hidden: false };
        let hidden = Focusable { connected: true, hidden: true };
        assert_eq!(restore_focus(Some(1), Some((2, gone))), Some(1));
        assert_eq!(restore_focus(Some(1), Some((2, hidden))), Some(1));
        assert_eq!(restore_focus(None, Some((2, hidden))), None);
    }
}
