//! FX14 — `focusCtrlSection` (`control-navigation.js:110-125`): 1.5.26 scrolls a card that just
//! OPENED into the page port whenever its frame does not fit, so a card near the bottom reveals its
//! body instead of looking like the tap did nothing. Quoted rules:
//! * `const pr=page.getBoundingClientRect(), dr=d.getBoundingClientRect(); if(dr.top>=pr.top+6 &&
//!   dr.bottom<=pr.bottom-6) return;` then `d.scrollIntoView({block:"nearest"})` — the ±6 px band
//!   and the NEAREST-edge alignment are the whole rule (a card taller than the port aligns its top,
//!   a card whose top is above the port aligns its top, otherwise its bottom);
//! * `if(page.id==="ctrlpage-content")return;` (`:114`) — the Messages page keeps its own anchor
//!   (`keepMessagesAnchor`), so it is skipped here;
//! * the resulting offset is clamped by the scroller itself (`scrollHeight - clientHeight`).
//!
//! FX26c — the Messages ANCHOR (`keepMessagesAnchor`, `control-navigation.js:136-142`). Opening a
//! card on `#ctrlpage-content` collapses the page's other `details.ctrlsec` (`:274-276`, the page is
//! `data-accordion`), so every card BELOW the one that just collapsed moves UP by that body's
//! height — including the card under the finger. 1.5.26 pins the pressed summary instead:
//! * `:264` `const beforeTop=msgPage && d.open ? summary.getBoundingClientRect().top : null;` —
//!   `beforeTop` is recorded ONLY when the toggle is an OPEN (`d.open` already carries the NEW
//!   state when the `toggle` event fires), measured before the accordion collapse at `:274-276`;
//! * `:139` `page.scrollTop += anchor.getBoundingClientRect().top - beforeTop;` — the delta is
//!   (top AFTER - top BEFORE), so a card pushed up by `D` px scrolls the page up by `D` px
//!   (`scrollTop -= D`) and keeps its screen y. NOTE: a sign-flipped delta is the classic
//!   scroll-frame bug and double the error, which is why the gate asserts IDENTITY of the anchor's
//!   painted y per card (1 px), not "something moved";
//! * `:140` `clampMessagesScroll(page)` → `:126-134`: `scrollTop` clamped into
//!   `[0, scrollHeight - clientHeight]` after the paint, `0` when the page fits;
//! * `:270` the CLOSE direction records no `beforeTop` (`:264` yields `null`) — it only calls
//!   `clampMessagesScroll`, so a collapse never anchors, it just cannot leave the port short;
//! * `:278` anchors immediately and `:280` re-runs the same call from `queueCtrlSectionLoad`'s
//!   completion (the lazy body lands after the toggle). Native paints the body in the SAME build,
//!   so one application of the delta covers both: it is applied as a PRE-BUILD scroll change and
//!   rides in the ONE rebuild the toggle already pays for (FX25's one-build rule, no second build).
//!
//! The anchor is the card FRAME's top: `summary` = frame top + 1 border + 12 card padding
//! (`control_overview.rs:74-84`), a constant inset, so anchoring either is the same screen y.
use crate::kiosk::app_route::Session;
use crate::kiosk::apps::control::Tab;
use crate::render::Replay;
// `details.ctrlsec`'s closed frame (quoted from the capture): a card that collapses leaves exactly
// this behind, so the content ABOVE a lower card shrinks by `open_h - SEC_CLOSED` — the whole delta
// `keepMessagesAnchor` has to cancel.
use crate::scene_build::control_overview::SEC_CLOSED;

/// FX83: the DOM index of the console's OPEN card on the page it is showing — what WebKit's anchor
/// pins. `None` when nothing is open, and for the Messages page, whose `#ctrlpage-content` owns its
/// own anchor (`control-navigation.js:113-114`).
fn open_card_index(c: &crate::kiosk::apps::control::Control) -> Option<usize> {
    use crate::kiosk::apps::control::Tab;
    match c.tab {
        Tab::Overview => {
            if c.status_open {
                Some(0)
            } else if c.health_open {
                Some(1)
            } else if c.qa_open {
                Some(2)
            } else {
                None
            }
        }
        Tab::Display => c.display_open,
        Tab::Calendars => c.cal_open,
        Tab::Content => None,
        Tab::System => c.system_open,
        Tab::Settings => c.settingspage.as_ref().and_then(|s| s.open),
    }
}

impl Session {
    /// FX83 — the console's OPEN page offset: WebKit's own SCROLL ANCHORING.
    ///
    /// When a page opens with its FIRST card OPEN and that card is TALLER than the page port,
    /// WebKit lays the page out and then pins the card's BORDER box to the port's top edge: the
    /// page's `scrollTop` lands on the card's own `margin-top` (`details.ctrlsec{margin:12px 0}`,
    /// `control-status-maintenance.css:7`), so the card reads flush with the page top while its
    /// margin stays intact.
    ///
    /// MEASURED (the 1024x600 witnesses, `#ctrlmain .ctrlpage.show` scrollTop / first card):
    /// * `control_1024x600` Overview — 12 / 495.5625 tall in a 291 px port;
    /// * `controlcals_1024x600` — 12 / 2253; `controlsetprofile_1024x600` — 12 / 531;
    ///   `controlsysupdate_1024x600` — 12 / 654.375.
    ///
    /// The COUNTER-examples are what make the rule "the first card is OPEN **and** does not fit",
    /// never "the page overflows": `controlmsg`/`controltemp_1024x600` open at 0 with a 102 px
    /// CLOSED first card (its frame sits at page+12), and every `controldisplay*_1024x600` the
    /// same. 1920x1080 is untouched for the same reason — the Overview card fits the 715 px port
    /// there, so `scrollTop` stays 0 and the card keeps its margin (`control_1920x1080`: page 258,
    /// card 270).
    ///
    /// One-shot ([`crate::kiosk::apps::control::Control::open_anchored`]) and applied as a
    /// RE-PLACE ([`Self::repage`]), so the open still costs the ONE build the FX26p table pins.
    pub(crate) fn anchor_open_page(&mut self) {
        let Some(c) = self.control.as_mut() else { return };
        if c.open_anchored {
            return;
        }
        c.open_anchored = true;
        let Some(cb) = self.control_build.as_ref() else { return };
        // D52: the console is the BALANCED tier on every device, so the anchor rule always applies
        // (the lite tier's `contain:layout paint` used to keep it from firing).
        let Some(want) = crate::scene_build::control_anchor::open_scroll(c.scroll, cb.page, &cb.cards, open_card_index(c), cb.max_scroll()) else { return };
        let Some(c) = self.control.as_mut() else { return };
        c.scroll = want;
        self.repage(-want);
    }

    /// Bring the card that just opened (`tag`, its frame BEFORE the toggle was `prev`) into the page
    /// port. True = it moved the page and repainted.
    pub(crate) fn focus_opened_card(&mut self, tag: &str, prev: [f64; 4], rp: &mut Replay) -> bool {
        // FX63-2: `focusCtrlSection` snapshots the page's input epoch HERE
        // (`control-navigation.js:115` `const inputEpoch=state?state.inputEpoch:0`) and compares it
        // in its deferred callback — every card's own toggle is counted before this call, so a tap
        // never cancels its own scroll, but anything the household does afterwards does.
        if let Some(c) = self.control.as_mut() {
            c.focus_epoch = c.input_epoch;
        }
        // The Messages page owns its anchor; 1.5.26's helper returns before scrolling it.
        if self.control.as_ref().is_none_or(|c| c.tab == Tab::Content) {
            return false;
        }
        let Some(cb) = self.control_build.as_ref() else { return false };
        let Some(card) = cb.cards.iter().find(|(t, _)| t == tag).map(|(_, r)| *r) else { return false };
        // Only a card that GREW is an open: a collapse (or a tap that did nothing) is untouched.
        if card[3] <= prev[3] + 1.0 {
            return false;
        }
        let page = cb.page;
        let (ptop, pbot) = (page[1] + 6.0, page[1] + page[3] - 6.0);
        let (top, bottom) = (card[1], card[1] + card[3]);
        let delta = if top >= ptop && bottom <= pbot {
            0.0
        } else if bottom - top > page[3] || top < ptop {
            top - ptop
        } else {
            bottom - pbot
        };
        let max = cb.max_scroll();
        let Some(c) = self.control.as_mut() else { return false };
        let before = c.scroll;
        let want = (before + delta).clamp(0.0, max);
        if (want - before).abs() < 0.5 {
            return false;
        }
        let _ = rp;
        c.scroll = want;
        // FX26n: the requested offset is a pure translation of the page body, so it rides the build
        // the toggle already paid for (`repage`) instead of paying a second one — a card open used to
        // cost 3 console builds (scroll + focus bank + toggle).
        //
        // FX26t: the translation is what the offset ACTUALLY moved, not the requested `delta`. When
        // the port clamps the focus scroll (`block:\"nearest\"` past `scrollHeight - clientHeight`)
        // the two differ, and shifting the hit bank and the card frames by the request left them
        // 6 px off the page a rebuild at that offset paints (1920x1080: `sec:qa` requests 152.6,
        // `scrollTop` stops at 146.6) — so a press on the very control it scrolled to missed it.
        self.repage(before - want);
        true
    }

    /// A console card's PRE-ANSWER body arrived on the lane: the card `owed` its first read and the
    /// answer is in, so the body the household asked for is on screen NOW. 1.5.26's
    /// `focusCtrlSection` (`control-navigation.js:105-125`) runs its `scrollIntoView` from
    /// `ctrlAfterPaint` — one rAF + timeout AFTER the frame that paints the body — so the rule is
    /// applied to the body as it is PAINTED, never to the empty card the press found. The native's
    /// deferred equivalent is the adopt's own rebuild, so the same rule is re-run against it (the
    /// press-time call measured the pre-answer card, `control_set_pending` / `control_disp_pending`).
    /// Returns the card's tag and the frame it had BEFORE the rebuild (what `focus_opened_card` needs
    /// to tell a growth from a collapse), or `None` when no card is waiting on a body — or when the
    /// page's input epoch moved since the toggle, which is `focusCtrlSection`'s own `:118` guard
    /// (FX63-2, [`Session::owed_card`]).
    pub(crate) fn arriving_card(&self) -> Option<(String, [f64; 4])> {
        self.owed_card()
    }

    /// FX26c — `keepMessagesAnchor` (`control-navigation.js:136-142`) as a PRE-BUILD scroll change.
    ///
    /// `tag` is the pressed card, `prev_open` the Messages card that was open BEFORE the press.
    /// Opening card `c` collapses the accordion's other card `j` (`:274-276`); with `j < c` every
    /// card at or below `c` loses `j`'s body height `D` and slides up the page. 1.5.26 answers with
    /// `scrollTop += top_after - top_before` = `scrollTop - D` (`:139`), clamped into
    /// `[0, scrollHeight - clientHeight]` (`:126-134`), so the pressed summary keeps its screen y.
    /// The delta is exact before the build: every card between `j` and `c` is a CLOSED card whose
    /// frame is `SEC_CLOSED` whatever the page width, and `j`'s own open frame is already known
    /// (`ControlBuild::cards`), so nothing needs the new body to be measured first — which is what
    /// keeps this inside the ONE rebuild the toggle triggers.
    ///
    /// No anchor on a CLOSE (`:264` records no `beforeTop` there): the collapse only shrinks the
    /// content BELOW the summary, so its y is already unchanged, and the port clamp that `:270`
    /// asks for is `rebuild_control`'s own post-build clamp. Returns true when it moved the page.
    pub(crate) fn anchor_messages_card(&mut self, tag: &str, prev_open: Option<usize>) -> bool {
        let Some(c) = self.control.as_ref() else { return false };
        if c.tab != Tab::Content {
            return false;
        }
        let Some(open) = c.content_open else { return false };
        // The press must be the card that is opening, and only a card ABOVE it can have collapsed
        // onto it (a sibling below it moves, not this summary).
        if tag != format!("sec:content:{open}") || prev_open.into_iter().all(|j| j >= open) {
            return false;
        }
        let Some(prev) = prev_open.filter(|j| *j < open) else { return false };
        let Some(cb) = self.control_build.as_ref() else { return false };
        // The sibling's OPEN frame from the build the press was read off: its body is what the
        // accordion is about to take away.
        let key = format!("sec:content:{prev}");
        let Some(open_h) = cb.cards.iter().find(|(t, _)| *t == key).map(|(_, r)| r[3]) else { return false };
        let shrink = open_h - SEC_CLOSED;
        if shrink < 0.5 {
            return false;
        }
        let Some(c) = self.control.as_mut() else { return false };
        // `:139` `scrollTop += top_after - top_before` with `top_after - top_before = -shrink`.
        // `[0, …]` at `:126-134`: the page cannot scroll above its own top, so a shrink larger than
        // the current offset is only partially cancelled (the reference behaves the same).
        let want = (c.scroll - shrink).max(0.0);
        if (want - c.scroll).abs() < 0.5 {
            return false;
        }
        c.scroll = want;
        true
    }
}
