//! F6 — the GESTURE-ONLY action table, split out of `actions.rs` for the 400-line guard: the
//! per-surface triple-tap gap and the rows that need no scene data (launcher, moon, radar, the
//! footer stale pill). `actions` re-exports both, so every call site keeps its path.
use super::actions::{Action, TapGesture};

/// Triple-tap gap for this surface: the lane uses 800 ms (messages-options.js:209); the moon and
/// the weather block use the `bindTripleTap` default 650 (boot.js:79,81).
pub fn triple_gap_ms(key: &str) -> Option<f64> {
    // A press on the launcher button is NOT the lane's triple surface: the JS ignores `.cb-launch`
    // presses (messages-options.js:196-198), so the launcher keeps its own SINGLE-tap binding.
    if key.contains("button.cb-launch#cblaunch") || key.contains(".cb-launch-dots") {
        return None;
    }
    // FX68: `#familyboardfooter` is a `<button>` too, and `messages-options.js:196-198` ignores any
    // press whose target `closest()`es `button` — so the lane's triple tap never starts on it. The
    // footer has its own SINGLE tap (`family-board-footer.js:50` `bindTap(root, openFamilyBoard)`).
    if key.contains("#familyboardfooter") {
        return None;
    }
    // `#sun` and `#stale` live INSIDE the lane (`section#compliment`), so their owner keys also
    // contain the lane's key: test them FIRST. The lane ignores presses inside `#sun,#stale`
    // (messages-options.js:196-198); only `#sun .moon` has its own binding (boot.js:79).
    if key.contains("div#wxnow") || key.contains(".moon") {
        Some(650.0)
    } else if key.contains("button#stale") || key.contains("button.show#stale") {
        // F6: `bindTripleTap(pill, openHealthWarningSilencePopup, 700, …)`
        // (`health-warning-actions.js:123`).
        Some(700.0)
    } else if key.contains("div#sun") {
        None
    } else if key.contains("section.has-app-launcher#compliment") {
        Some(800.0)
    } else {
        None
    }
}

/// FX18: the key a TRIPLE-tap recogniser binds to — the owner-key prefix up to and including the
/// element `bindTripleTap` is attached to (`#wxnow`, `.moon`, `#stale`, the lane), so presses on
/// DIFFERENT children of that element (the big temperature, the icon, a UV pill …) cluster into
/// one triple exactly as the DOM listener on the parent does (`boot.js:79-81`,
/// `health-warning-actions.js:123`, `messages-options.js:196-209`). Single-tap surfaces keep
/// their leaf key. Precedence follows [`triple_gap_ms`] (`#sun`/`#stale`/the launcher live inside
/// the lane and are tested first).
pub fn bind_key(key: &str) -> String {
    triple_gap_ms(key).map_or_else(|| key.to_string(), |_| {
        let marks: &[&str] = if key.contains("div#wxnow") {
            &["div#wxnow"]
        } else if key.contains(".moon") {
            &[".moon"]
        } else if key.contains("button#stale") || key.contains("button.show#stale") {
            &["button#stale", "button.show#stale"]
        } else {
            &["section.has-app-launcher#compliment"]
        };
        let segs: Vec<&str> = key.split('>').collect();
        match segs.iter().position(|s| marks.iter().any(|m| s.contains(m))) {
            Some(i) => {
                // A text run's `~tN` suffix rides the leaf segment; the bound ELEMENT is the same
                // for its box and its runs, so the suffix is not part of the binding.
                let mut k = segs[..=i].join(">");
                if let Some(p) = k.rfind('~') && !k[p..].contains('>') { k.truncate(p); }
                k
            }
            None => key.to_string(),
        }
    })
}

/// Rows that need no scene data (gesture-only): also the fallback when the scene has no target.
pub fn resolve_gesture_only(key: &str, g: TapGesture) -> Option<Action> {
    if g == TapGesture::TripleTap {
        // The launcher button lives inside the lane; its presses are ignored by the lane's
        // triple tap (messages-options.js:196-198), so a triple there is no row at all.
        if key.contains("button.cb-launch#cblaunch") || key.contains(".cb-launch-dots") {
            return None;
        }
        if key.contains("div#wxnow") {
            return Some(Action::Radar);
        }
        // `#sun`/`#stale` are inside the lane, so they are resolved BEFORE it (see triple_gap_ms).
        if key.contains(".moon") {
            return Some(Action::Control);
        }
        if key.contains("button#stale") || key.contains("button.show#stale") {
            // A triple tap on the footer pill opens the health-warning silence controls
            // (`health-warning-actions.js:119-134`); a single press does nothing.
            return Some(Action::HealthWarning);
        }
        if key.contains("div#sun") {
            return None; // sunrise/sunset text: the lane ignores `#sun` (messages-options.js:197)
        }
        if key.contains("section.has-app-launcher#compliment") {
            return Some(Action::MessageOptions);
        }
        return None;
    }
    if g != TapGesture::Tap {
        return None;
    }
    if key.contains("div.msgpopactions[") {
        if key.contains("button.msgpopbtn.primary") {
            return Some(Action::MessagePopupSkip);
        }
        if key.contains("button.msgpopbtn.warn") {
            return Some(Action::MessagePopupRemove);
        }
        if key.contains("button.msgpopbtn.ghost") {
            return Some(Action::MessagePopupCancel);
        }
        if key.contains("button.msgpopbtn[") {
            return Some(Action::MessagePopupFewer);
        }
        return None;
    }
    // The launcher button is inside the lane and is checked first (messages-options.js:196-198
    // ignores `.cb-launch`), so it must win over the lane's own rows.
    if key.contains("button.cb-launch#cblaunch") || key.contains(".cb-launch-dots") {
        return Some(Action::AppLauncher);
    }
    if key.contains("#familyboardfooter") {
        return Some(Action::FamilyBoard);
    }
    if key.contains("button.show#snapback") {
        // The home offset is the scene's current-week row top (`CALENDAR_SCROLL_HOME.top`);
        // `resolve` fills it in because only the scene knows it — see `resolve`.
        return Some(Action::SnapBackHome { home: 0.0 });
    }
    None
}
