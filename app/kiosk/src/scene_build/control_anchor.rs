//! FX83 — the console's OPEN page offset: WebKit's own SCROLL ANCHORING, as one pure rule.
//!
//! When a page opens with a card OPEN and that card TALLER than the page port, WebKit lays the page
//! out and then pins the OPEN card's BORDER box to the port's top edge:
//! `#ctrlmain .ctrlpage.show`'s `scrollTop` lands on the card's own content offset, so the card
//! reads flush with the page top and everything above it is scrolled out.
//!
//! MEASURED (all `*_1024x600` captures; scrollTop / the open card's content offset):
//! * `control` Overview — 12: the status card is the FIRST card and the Overview's cards are direct
//!   children of the page, so its offset is its own 12 px `margin-top`;
//! * `controlsetprofile` — 12 (`#ctrlstack-control`'s first card, 531 tall in a 291 px port);
//! * `controlcals` — 12 / `controlsysupdate` — 12 (first card, 2253 and 654.375 tall);
//! * `controlsetsec` — 114: the SECURITY card is the page's SECOND card (the profile card above it
//!   is closed), so the whole page rides up by its offset and it lands exactly on the port top;
//! * `controldisplays` / `controldisplaym` — the same rule for the 6th and 5th Display cards (the
//!   first card is painted at -82 in both, i.e. `scrollTop` 354 and 468).
//!
//! Three facts bound the rule, each with its own witness:
//! * **a card must be OPEN** — a page whose cards are all closed never moves;
//! * **it must not fit** — `control_1920x1080`'s Overview card (495.5625) fits the 715 px port and
//!   opens at 0, keeping its 12 px margin (page 258, card 270);
//! * **the tier is BALANCED** (D52: the native console is base on every device, so this rule now
//!   runs everywhere). The lite tier's `contain:layout paint` (`lite-performance.css:33-40`) kept
//!   WebKit's anchor from firing — a contained subtree cannot move its ancestors' layout — which is
//!   why the old 1920x1080 lite captures (`controlcals_1920x1080`: the same 2253 px open card in a
//!   715 px port) opened at 0. The base twins of those units anchor.
//! * **the Messages page keeps its own anchor** — `controlmsg`/`controltemp_1024x600` open at 0
//!   even with an open card below the fold, because `#ctrlpage-content` is excluded from
//!   `focusCtrlSection` and owns `keepMessagesAnchor` instead (`control-navigation.js:113-114`).
//!   The caller passes `open = None` for that page.
//!
//! The rule is applied ONCE per open (`Control::open_anchored`), so it can never undo a household's
//! own scrolling; it is deliberately not re-derived on every rebuild the way WebKit may re-anchor a
//! live document.

/// Where a freshly-opened page's scroller sits, or `None` when the layout leaves it alone.
///
/// `open` is the DOM index of the page's OPEN card (`None` = no card open, or a page that owns its
/// own anchor). `scroll` is the offset the console was opened with (0 for a fresh open), `port` the
/// page's own scroll port, `cards` every card frame in PAGE coordinates and `max` its
/// `scrollHeight - clientHeight`.
///
/// The rule is `scrollIntoView({block:"nearest"})` (`control-navigation.js:121`) applied to the open
/// card on a page that is not yet scrolled, which has exactly two branches:
/// * the card is TALLER than the port — the nearest edge is its top, so the page pins it to the
///   port top (`card.y - port.y`): every 1024x600 witness (495.5625 / 729 / 2253 px cards in a
///   291 px port -> 12, 114, 12);
/// * the card FITS the port but its BOTTOM hangs below it — the nearest edge is the bottom, so the
///   page moves just far enough to flush it (`card.bottom - port.bottom`): every 1920x1080 `_base`
///   witness (`controldisplaym`: 726 + 648 - 973 = 401; `controlsettodo`: 726 + 703 - 973 = 456;
///   `controlcalsched`: 840 + 715 - 973 = 582).
/// A card that already sits inside the port, a carried offset (the household's own scroll) and a
/// page with no open card all leave the page alone.
pub fn open_scroll(scroll: f64, port: [f64; 4], cards: &[(String, [f64; 4])], open: Option<usize>, max: f64) -> Option<f64> {
    // Only the layout decides this: an offset the console was OPENED with is the household's.
    if scroll.abs() > 0.5 {
        return None;
    }
    let (pin, want) = pin_of(port, cards, open?);
    let _ = pin;
    let want = want?.clamp(0.0, max);
    (want >= 0.5).then_some(want)
}

/// Which edge of the page port the open anchor pins, and the raw (unclamped) offset it asks for.
///
/// Callers need the EDGE, not just the offset: a page pinned to its port's BOTTOM lands at the same
/// absolute y on every rail height (the page's bottom edge does not move), while a page pinned to
/// its port's TOP rides the rail. The capture gates' approved page shift reads this to know whether
/// their `approved_dy` translation applies.
pub fn pin_of(port: [f64; 4], cards: &[(String, [f64; 4])], open: usize) -> (Pin, Option<f64>) {
    let Some(card) = cards.get(open).map(|c| c.1) else { return (Pin::None, None) };
    let (port_top, port_bottom) = (port[1], port[1] + port[3]);
    if card[3] > port[3] + 0.5 {
        (Pin::Top, Some(card[1] - port_top))
    } else if card[1] + card[3] > port_bottom + 0.5 {
        (Pin::Bottom, Some(card[1] + card[3] - port_bottom))
    } else {
        (Pin::None, None)
    }
}

/// The edge [`pin_of`] names — see there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    None,
    Top,
    Bottom,
}

#[cfg(test)]
mod tests {
    use super::open_scroll;

    fn card(y: f64, h: f64) -> (String, [f64; 4]) {
        ("sec:overview:0".to_string(), [71.0, y, 882.0, h])
    }

    /// The 1024x600 Overview witness: page top 260, the status card at 272 (its 12 px margin),
    /// 495.5625 tall in a 291 px port -> the page opens at 12.
    #[test]
    fn an_open_first_card_pins_the_page_to_its_own_offset() {
        let port = [57.0, 260.0, 882.0, 291.0];
        assert_eq!(open_scroll(0.0, port, &[card(272.0, 495.5625)], Some(0), 457.0), Some(12.0));
    }

    /// `controlsetsec_1024x600`: the SECOND card is the open one (114 px into the page, 729 tall)
    /// and the page pins IT, not the closed first card.
    #[test]
    fn an_open_card_below_a_closed_one_pins_too() {
        let port = [57.0, 260.0, 882.0, 291.0];
        let cards = [card(260.0, 102.0), card(374.0, 729.0)];
        assert_eq!(open_scroll(0.0, port, &cards, Some(1), 828.0), Some(114.0));
    }

    /// The 1920x1080 witness: the same card in a 715 px port fits AND sits inside it, so the page
    /// stays at 0 and the card keeps its margin.
    #[test]
    fn a_card_that_fits_never_moves_the_page() {
        let port = [249.0, 258.0, 1422.0, 715.0];
        assert_eq!(open_scroll(0.0, port, &[card(270.0, 495.5625)], Some(0), 449.0), None);
    }

    /// `controldisplaym_1920x1080_base`: the open card FITS the 715 px port but hangs 401 px below
    /// it, so the page flushes its BOTTOM edge (`scrollIntoView({block:"nearest"})`'s other branch).
    #[test]
    fn a_card_that_fits_but_hangs_below_flushes_its_bottom_edge() {
        let port = [249.0, 258.0, 1422.0, 715.0];
        let cards = [card(270.0, 102.0), card(384.0, 102.0), card(498.0, 102.0), card(612.0, 102.0), card(726.0, 648.0)];
        assert_eq!(open_scroll(0.0, port, &cards, Some(4), 900.0), Some(401.0));
    }

    /// `controlsettodo_1920x1080_base` (456) and `controlcalsched_1920x1080_base` (582): the same
    /// branch on a 703 px and a 715 px card, four and five closed cards above it.
    #[test]
    fn the_bottom_flush_reads_the_open_cards_own_frame() {
        let port = [249.0, 258.0, 1422.0, 715.0];
        let mut cards: Vec<(String, [f64; 4])> = (0..4).map(|i| card(270.0 + 114.0 * i as f64, 102.0)).collect();
        cards.push(card(726.0, 703.0));
        assert_eq!(open_scroll(0.0, port, &cards, Some(4), 1200.0), Some(456.0));
        let mut cards: Vec<(String, [f64; 4])> = (0..5).map(|i| card(270.0 + 114.0 * i as f64, 102.0)).collect();
        cards.push(card(840.0, 715.0));
        assert_eq!(open_scroll(0.0, port, &cards, Some(5), 1200.0), Some(582.0));
    }

    /// A page that cannot scroll that far takes its own end: the request is clamped to
    /// `scrollHeight - clientHeight`, never past it.
    #[test]
    fn the_bottom_flush_is_clamped_to_the_pages_own_end() {
        let port = [249.0, 258.0, 1422.0, 715.0];
        assert_eq!(open_scroll(0.0, port, &[card(726.0, 648.0)], Some(0), 120.0), Some(120.0));
    }

    /// `controlcals_1920x1080_base`: the 2253 px open card does NOT fit the 715 px port, so the base
    /// anchor pins the page to the card's own offset — the lite tier's `contain:layout paint` was
    /// the only thing that ever suppressed this rule.
    #[test]
    fn a_first_card_taller_than_the_port_pins_at_every_size() {
        let port = [249.0, 258.0, 1422.0, 715.0];
        assert_eq!(open_scroll(0.0, port, &[card(270.0, 2253.0)], Some(0), 1538.0), Some(12.0));
    }

    /// The Messages witnesses (`controlmsg`, `controltemp`): the page owns its anchor, so the
    /// caller passes no open card and the page stays at 0.
    #[test]
    fn a_page_that_owns_its_anchor_is_left_alone() {
        let port = [57.0, 260.0, 882.0, 291.0];
        let cards = [card(272.0, 102.0), card(386.0, 383.0)];
        assert_eq!(open_scroll(0.0, port, &cards, None, 501.0), None);
    }

    /// A carried offset is the household's, an unopened page has nothing to pin, and an index past
    /// the page's cards is a no-op rather than a panic.
    #[test]
    fn a_carried_offset_or_a_stale_index_is_a_no_op() {
        let port = [57.0, 260.0, 882.0, 291.0];
        assert_eq!(open_scroll(120.0, port, &[card(-60.0, 495.5625)], Some(0), 457.0), None);
        assert_eq!(open_scroll(0.0, port, &[card(272.0, 495.5625)], Some(7), 457.0), None);
        assert_eq!(open_scroll(0.0, port, &[], Some(0), 457.0), None);
    }
}
