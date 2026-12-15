//! FX100 — the idle loop's per-item owner classifications, memoised across frames.
//!
//! Every frame the loop asked the same questions of every item in the scene by string search on its
//! owner key: "is this `#snapback`?" (`bare_button`, `paint_fades`), "is this the alert banner?"
//! (`alertbar::repaint_over`), and twice "which items are the calendar's week rows / today's cell?"
//! (`calendar_home_top`, from `IdleReturn::pump` and `snapback::set_away`). On a 1.5 k-item dashboard
//! that is ~7.5 k `str::contains`/`split` walks per frame — and the loop runs a frame for every clock
//! second and every message-fade step — for answers that only change when an item does.
//!
//! An item's answer is a pure function of its owner key, and items are immutable behind their `Arc`
//! (scenes replace a slot's `Arc`, they never mutate through one). So the memo keeps, per item slot,
//! a `Weak` to the item it classified and the answer bits; a later scene re-uses the bits of every
//! slot whose `Arc` is the SAME allocation and classifies only the slots that changed. The `Weak` is
//! what makes pointer identity exact — an allocation cannot be freed and its address reused while a
//! weak reference to it lives — and, unlike an `Arc`, it never keeps a closed surface's items (a
//! radar picture, a console page) resident: their contents drop with the last strong owner.
//! The answers are produced by the very predicates the scans used
//! ([`classify`]), so every caller sees the item list it saw before — only the walk is gone.
//! Gate: `tests/fx100_scene_index.rs` (memo == fresh scan over edited, reordered, grown and shrunk
//! scenes; the loop paths' pixels are pinned by the existing step/oracle gates).
use std::cell::RefCell;
use std::sync::{Arc, Weak};

use crate::render::{Item, Scene};

/// `snapback::is_snapback`
pub const SNAPBACK: u8 = 1;
/// `alertbar::is_banner` (`#alertbar[` / `#alerttab[`)
pub const BANNER: u8 = 2;
/// `calhome::week_row` is `Some` (a `.weekrow` box inside `#calscroll`)
pub const WEEKROW: u8 = 4;
/// `actions::today_pos` is `Some` (today's day cell, with a parsable row/col)
pub const TODAY: u8 = 8;

/// The answer bits of one item — the ONLY place the predicates are evaluated for the memo.
pub fn classify(it: &Item) -> u8 {
    let mut f = 0;
    if super::snapback::is_snapback(it) { f |= SNAPBACK; }
    if super::alertbar::is_banner(it) { f |= BANNER; }
    if super::calhome::week_row(it).is_some() { f |= WEEKROW; }
    if super::actions::today_pos(it).is_some() { f |= TODAY; }
    f
}

#[derive(Default)]
struct Slot {
    /// `scene.items.as_ptr()` when last seen — only CHOOSES the slot; identity is per item below
    buf: usize,
    items: Vec<Weak<Item>>,
    flags: Vec<u8>,
    used: u64,
}

impl Slot {
    /// Bring the slot up to `sc` and return its bits: N pointer compares, a classify per changed item.
    fn sync(&mut self, sc: &Scene) -> &[u8] {
        let n = sc.items.len();
        self.items.truncate(n);
        self.flags.truncate(n);
        for (i, it) in sc.items.iter().enumerate() {
            if i < self.items.len() {
                if !std::ptr::eq(self.items[i].as_ptr(), Arc::as_ptr(it)) {
                    self.items[i] = Arc::downgrade(it);
                    self.flags[i] = classify(it);
                }
            } else {
                self.items.push(Arc::downgrade(it));
                self.flags.push(classify(it));
            }
        }
        self.buf = sc.items.as_ptr() as usize;
        &self.flags
    }
}

/// Two slots: the loop asks about the BASE scene (idle return, away) and the COMPOSED scene (step
/// paint) every frame; both stay warm instead of one evicting the other.
#[derive(Default)]
struct Memo {
    slots: [Slot; 2],
    clock: u64,
}

thread_local! {
    static MEMO: RefCell<Memo> = RefCell::new(Memo::default());
}

/// Run `f` over `sc`'s answer bits (index-aligned with `sc.items`). `f` must not call back in here.
pub fn with_flags<R>(sc: &Scene, f: impl FnOnce(&[u8]) -> R) -> R {
    MEMO.with(|m| {
        let mut m = m.borrow_mut();
        m.clock += 1;
        let now = m.clock;
        let buf = sc.items.as_ptr() as usize;
        let n = sc.items.len();
        // the slot that last saw this buffer at this length; else the least recently used one
        let k = (0..2).find(|&k| m.slots[k].buf == buf && m.slots[k].items.len() == n)
            .unwrap_or_else(|| if m.slots[0].used <= m.slots[1].used { 0 } else { 1 });
        let s = &mut m.slots[k];
        s.used = now;
        f(s.sync(sc))
    })
}

/// Indices of the items carrying `bit`, in scene order.
pub fn indices(sc: &Scene, bit: u8) -> Vec<usize> {
    with_flags(sc, |fl| fl.iter().enumerate().filter(|(_, f)| **f & bit != 0).map(|(i, _)| i).collect())
}

/// Drop the memo's references (tests; a long-lived thread that stops painting).
pub fn clear() {
    MEMO.with(|m| *m.borrow_mut() = Memo::default());
}
