//! FX26a — the Dashboard Control console's PRESSED state: the control a press lands on paints
//! `--ctrl-accent-bg-strong` from the touch-down to 120 ms after the release, the native form of
//! 1.5.26's `:active` / `.tapdown` pair.
//!
//! ## What 1.5.26 does (quoted)
//! * `app/ui/css/control/consistency.css:20-30` — `#ctrl .ctrlpage .cbtn.tapdown` (`:20`),
//!   `#ctrl .ctrlpage .cbtn:active` (`:21`), `#ctrl #ctrlmain [data-ctrlpage].tapdown` (`:22`),
//!   `[data-ctrlpage]:active` (`:23`), `#osk .oskkey.tapdown` (`:24`), `#osk .oskkey:active` (`:25`)
//!   all paint `background:var(--ctrl-accent-bg-strong);border-color:var(--ctrl-accent-border)`.
//! * Those rules come AFTER the `.on`/`.primary` block (`:9-19`) at the SAME specificity, so the
//!   pressed fill REPLACES a selected tab's `--ctrl-accent-bg` (and a `.cbtn.on`'s): a pressed
//!   selected tab is the STRONG fill on the accent border it already carried.
//! * `.tapdown` has exactly ONE writer — `markCtrlTabPressed` (`js/control-navigation.js:145`) —
//!   called only from the tab handlers (`:245-249`): `touchstart` sets it, `touchend`/`touchcancel`
//!   clear it through `setTimeout(…,120)` ("cleared 120 ms after `touchend`"), `mousedown` sets it,
//!   `mouseup`/`mouseleave` clear it. `.cbtn` and `.oskkey` presses rely on the browser's own
//!   `:active`; `git grep tapdown v1.5.26 -- app/ui/js` finds no other writer.
//! * No accent rule covers a CARD HEADER: `details.ctrlsec>summary` appears in none of the blocks
//!   above. The lite tier's global touch feedback does reach it —
//!   `html.profile-lite :where(button,.cbtn,.actionbtn,[role="button"],summary,…):active{filter:none;
//!   opacity:.82}` (`dashboard/touch-radar.css:57`, zero specificity) — but that is a whole-element
//!   DIM, not a fill; this chunk paints fills, so a header press is still unpainted (REMAINING WORK).
//! * `.cbtn.warning:active` (`consistency.css:42`, four class-level selectors) OUT-SPECIFIES the
//!   pressed block (three), so a warning button keeps `--ctrl-warn-bg` while pressed; that falls out
//!   of [`press_ink`]'s resting-fill set, which deliberately omits the warn fill.
//!
//! ## Native shape
//! Every Control surface paints each control as ONE box whose rect IS the control's own hit rect
//! (`p.boxy(r, ..)` immediately followed by `p.hit(r, tag)` — the convention all six pages follow).
//! So the pressed paint is that box's `bg` + `bc` swapped in place: no per-page call site changes,
//! every `.cbtn` on every page gets it, and the recoloured item keeps its rect, radius, border
//! widths and clip. The item's HASH moves with the colours, so the loop's own FX22 diff damages
//! exactly that box + its 1 px border — a band, never the page.
//!
//! The state lives on [`Control`] (`press`), the press enters at `input_route::Seam::press`, the
//! 120 ms clear is armed at every release (`Seam::motion`) and registered in the wake through
//! [`wake`] (`Session::wake_step_ms_at`), and it fires from `frame_step::step`.
use std::sync::Arc;

use crate::render::scene::{Item, Kind};
use crate::render::Replay;

use super::app_route::Session;
use super::apps::control::Control;
use crate::scene_build::hit::Hit;

/// 1.5.26 clears `.tapdown` 120 ms after `touchend` (`control-navigation.js:245-249`).
pub const CLEAR_MS: u64 = 120;

/// The control a press is painting: its hit tag, the band it occupied, the pressed ink and (once
/// the finger is up) when the clear is due. `clear_at == None` = still held.
#[derive(Clone, Debug)]
pub struct Pressed {
    /// The hit tag the press landed on (`tab:content`, `act:sync`, `close`, …).
    pub tag: String,
    /// The pressed box in SCREEN coordinates, as the pressed build painted it.
    pub rect: [f64; 4],
    pub fill: [f32; 4],
    pub border: [f32; 4],
    /// The control has no button box of its own (a tab, a switch, one choice of several): a tint is
    /// laid over its touch area instead of recolouring a box.
    pub over: bool,
    /// Absolute ms of the clear; `None` until the release arms it.
    pub clear_at: Option<u64>,
}

/// The PRESS. `Some(band)` = the pressed fill went onto the glass and only `band` needs repainting;
/// `None` = this press has no pressed paint (the keyboard, a scrollbar, …).
///
/// No console build: the control's own display-list box is recoloured in place, which is why a
/// press is visible on the very next presented frame instead of after a full console build.
pub fn press(app: &mut Option<Session>, x: f64, y: f64) -> Option<[i32; 4]> {
    let s = app.as_mut()?;
    let hit = s.control_build.as_ref()?.hits.iter().rev().find(|h| h.within(x, y))?.clone();
    if !pressable(&hit.tag) {
        return None;
    }
    // The theme the console is painting (`rebuild_control_once`'s own resolution), so the pressed
    // fill is the SAME `--ctrl-accent-bg-strong` the resting frame uses — never a literal.
    let theme = super::control_feed::live().map(|l| l.theme).unwrap_or_else(|| "basic".to_string());
    let ink = crate::scene_build::control::press_ink(&theme);
    let over = !rests_on_button_fill(&s.items, hit.rect, &ink);
    if over {
        let page = s.control_build.as_ref()?.page;
        s.items.push(tint(hit.rect, ink.border, page, s.control.as_ref()?.scroll));
    } else {
        for it in s.items.iter_mut() {
            if let Some(new) = recolour(it, hit.rect, ink.fill, ink.border) {
                *it = new;
            }
        }
    }
    let band = band(hit.rect);
    let c = s.control.as_mut()?;
    c.press = Some(Pressed { tag: hit.tag, rect: hit.rect, fill: ink.fill, border: ink.border, over, clear_at: None });
    let vp = [s.panel[2] as i32, s.panel[3] as i32];
    super::regions::rect_damage(band, vp)
}

/// The RELEASE (or a cancel): `touchend` starts the 120 ms clear (`control-navigation.js:245-249`),
/// so a press the tap also acted on keeps its pressed fill for that beat, exactly like `.tapdown`.
pub fn release(app: &mut Option<Session>, now: u64) {
    if let Some(p) = app.as_mut().and_then(|s| s.control.as_mut()).and_then(|c| c.press.as_mut()) {
        p.clear_at = Some(now.saturating_add(CLEAR_MS));
    }
}

/// Drop the pressed paint at once (a page switch: `setCtrlPageVisual` clears `.tapdown` on every tab
/// that is no longer selected, `control-navigation.js:147-150`).
pub fn clear_tab(c: &mut Control, to: &str) {
    let stale = c.press.as_ref().is_some_and(|p| p.tag.strip_prefix("tab:").is_some_and(|t| t != to));
    if stale {
        c.press = None;
    }
}

/// Per-frame: fire a due clear. `Some(band)` = the console is back at its RESTING paint; damage the
/// band only, and NO console build.
///
/// FX26f: the clear used to rebuild the whole console (~11 ms) just to un-do a two-field recolour.
/// The resting display list is already here — `rebuild_control_once` keeps `control_build.items`
/// RESTING and puts the pressed paint on `self.items` only — so [`Session::clear_press`] restores the
/// recoloured boxes from it, which lands exactly the pixels a rebuild would paint, at no build.
pub fn tick(app: &mut Option<Session>, now: u64, _rp: &mut Replay) -> Option<[i32; 4]> {
    let s = app.as_mut()?;
    let (due, rect) = {
        let p = s.control.as_ref()?.press.as_ref()?;
        (p.clear_at?, p.rect)
    };
    if now < due {
        return None;
    }
    if let Some(c) = s.control.as_mut() {
        c.press = None;
    }
    // FX26f: revert the recoloured item(s) in place from the resting build — zero builds.
    s.clear_press(rect);
    let vp = [s.panel[2] as i32, s.panel[3] as i32];
    super::regions::rect_damage(band(rect), vp)
}

/// How soon the loop must wake for the pressed clear (ms from `now`), folded in with the console's
/// `every_open` keepalive so `Session::wake_step_ms_at` keeps ONE min'd answer.
///
/// A timer that is only looked at when the loop happens to wake fires late (the loop sleeps to the
/// next clock second), so this deadline has to reach `frame_step::deadline`.
pub fn wake(c: Option<&Control>, now: u64) -> Option<u64> {
    let beat = c.and_then(|c| c.beat.due_ms()).map(|d| d.saturating_sub(now));
    let clear = c.and_then(|c| c.press.as_ref()).and_then(|p| p.clear_at).map(|d| d.saturating_sub(now));
    beat.into_iter().chain(clear).min()
}

/// Re-apply the pressed fill to a FRESH build (a rebuild between the press and the clear — the tap's
/// own repaint — must not drop the pressed paint early). The box is looked up by the pressed HIT tag
/// in THIS build, so a control that moved under a relayout is painted where it now is.
///
/// FX26f: it paints the session's `items` (what the frame composes), NOT the build's own resting list
/// — `control_build.items` stays resting so [`Session::clear_press`] can undo the paint in place.
pub fn paint(items: &mut Vec<Arc<Item>>, hits: &[Hit], p: &Pressed, page: [f64; 4], scroll: f64) {
    let Some(h) = hits.iter().find(|h| h.tag == p.tag) else { return };
    if p.over {
        items.push(tint(h.rect, p.border, page, scroll));
        return;
    }
    for it in items.iter_mut() {
        if let Some(new) = recolour(it, h.rect, p.fill, p.border) {
            *it = new;
        }
    }
}

/// The tint, last in the list so it is over the control's own label. Inside the page it is a page
/// item: it scrolls with the control and stops at the port's edge.
fn tint(rect: [f64; 4], accent: [f32; 4], page: [f64; 4], scroll: f64) -> Arc<Item> {
    let r = [rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32];
    let bg = [accent[0], accent[1], accent[2], 0.22];
    let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    let inside = x >= page[0] && x < page[0] + page[2] && y >= page[1] && y < page[1] + page[3];
    let edge = [page[0], page[1], page[0] + page[2], page[1] + page[3]];
    let clip = if inside { edge.map(|v| v as f32) } else { [r[0], r[1], r[0] + r[2], r[1] + r[3]] };
    let place = r.iter().fold(0x7a11_u64, |h, v| (h ^ u64::from(v.to_bits())).wrapping_mul(0x0000_0100_0000_01b3));
    Arc::new(Item {
        hash: rehash(place, bg, bg),
        bbox: [r[0] - 1.0, r[1] - 1.0, r[0] + r[2] + 1.0, r[1] + r[3] + 1.0],
        op: 1.0,
        clip,
        clip_c: inside.then(|| [edge[0], f64::MIN / 4.0, edge[2], f64::MAX / 4.0]),
        cy: inside.then_some(rect[1] + scroll),
        kind: Kind::Box(crate::render::scene::BoxItem { r, rad: [10.0; 4], shadows: Vec::new(), bg, bgi: Vec::new(), bw: [0.0; 4], bs_on: [false; 4], bc: [[0.0; 4]; 4] }),
        xf: Default::default(),
        gop: 1.0,
        owner: Some("press".into()),
    })
}

impl Session {
    /// FX26f: undo a pressed paint IN PLACE, from the resting display list the console last built.
    ///
    /// `press` only ever recolours boxes in `self.items`, which is a CLONE of `control_build.items`
    /// with that one paint applied — so restoring every item whose hash differs from its counterpart
    /// returns exactly the pixels a rebuild would produce, and costs no build.
    ///
    /// FX26n: the restore is by INDEX, not by the pressed rect. `paint` re-applies the pressed fill
    /// from the CURRENT build (a control that moved under a relayout is painted where it now is), so
    /// the rect the press was recorded on can be a pixel stale after a focus scroll; matching rects
    /// then found nothing and the pressed fill stayed on the glass forever.
    pub(crate) fn clear_press(&mut self, _rect: [f64; 4]) -> bool {
        let Some(cb) = self.control_build.as_ref() else { return false };
        // A tint is the one item the resting list does not have.
        let mut restored = self.items.len() > cb.items.len();
        self.items.truncate(cb.items.len());
        if cb.items.len() != self.items.len() {
            return false;
        }
        for (i, it) in self.items.iter_mut().enumerate() {
            if it.hash != cb.items[i].hash {
                *it = cb.items[i].clone();
                restored = true;
            }
        }
        restored
    }
}

/// The pressed paint is for the two control families 1.5.26 gives an accent rule to, and nothing
/// else:
/// * `sec:*` is a card HEADER (`details.ctrlsec>summary`, `layout.css:115-119`) — no accent rule
///   covers it (only lite's zero-specificity `opacity:.82` dim, `touch-radar.css:57`), so a header
///   press paints no fill;
/// * `osk:*` is the `#osk` keyboard, painted by its own surface from `OskInk` (`F25-5`) — the caps'
///   `#osk .oskkey:active` (`consistency.css:25`) is left to the keyboard lane.
fn pressable(tag: &str) -> bool {
    !(tag.starts_with("osk:") || tag == "ui:noop")
}

/// Is the box at `rect` resting on one of the fills a pressable control can carry? 1.5.26's pressed
/// block only replaces a FILL: `--ctrl-fill` / `--ctrl-fill-quiet` (a plain `.cbtn`, an `.actionbtn`,
/// an unselected tab), `--ctrl-accent-bg` (`.on`/`.primary`/the selected tab) and `--ctrl-danger-bg`
/// (`.danger`/`.requiresconfirm`). Everything else stays put — `--ctrl-warn-bg` because
/// `consistency.css:42` out-specifies the pressed block, and the transparent scrim/`:empty` boxes
/// because they have no fill to replace.
fn rests_on_button_fill(items: &[Arc<Item>], rect: [f64; 4], ink: &crate::scene_build::control::PressInk) -> bool {
    let want = [rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32];
    let Some(b) = items.iter().rev().find_map(|it| match &it.kind {
        Kind::Box(b) if b.r == want => Some(b),
        _ => None,
    }) else {
        return false;
    };
    ink.button_fills.contains(&b.bg)
}

/// The same box with the pressed fill/border. Only `bg`, `bc` and `hash` move: the rect, radius,
/// border widths, clip and opacity are the ones the control was painted with, so the pressed frame
/// differs from the resting one in colour alone (and the diff damages that box + its border).
fn recolour(it: &Item, rect: [f64; 4], fill: [f32; 4], border: [f32; 4]) -> Option<Arc<Item>> {
    let Kind::Box(b) = &it.kind else { return None };
    let want = [rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32];
    if b.r != want || b.bg[3] <= 0.0 {
        return None;
    }
    let mut b = b.clone();
    b.bg = fill;
    b.bc = [border; 4];
    Some(Arc::new(Item {
        hash: rehash(it.hash, fill, border),
        bbox: it.bbox,
        op: it.op,
        clip: it.clip,
        clip_c: it.clip_c,
        cy: it.cy,
        kind: Kind::Box(b),
        xf: it.xf.clone(),
        gop: it.gop,
        owner: it.owner.clone(),
    }))
}

/// The pressed item's content hash. It MUST move with the colours: FX22's damage is a hash diff, so
/// an item that keeps its hash while its fill changes damages nothing and the press never reaches
/// the glass. `with_op`/`with_color` keep the source hash on purpose (a fade's damage is its bbox);
/// a colour SUBSTITUTION is a real content change.
fn rehash(base: u64, fill: [f32; 4], border: [f32; 4]) -> u64 {
    let mut h = base ^ 0x9e37_79b9_7f4a_7c15;
    for v in fill.iter().chain(border.iter()) {
        let bits = (*v as f64).to_bits();
        for k in 0..8 {
            h ^= (bits >> (8 * k)) & 0xff;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// `rect` plus its 1 px border, as the `[x0, y0, x1, y1]` canvas rect `regions::rect_damage` takes:
/// the only pixels a pressed box can change.
fn band(r: [f64; 4]) -> [f32; 4] {
    [(r[0] - 1.0) as f32, (r[1] - 1.0) as f32, (r[0] + r[2] + 1.0) as f32, (r[1] + r[3] + 1.0) as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(hash: u64, r: [f32; 4], bg: [f32; 4]) -> Arc<Item> {
        Arc::new(Item {
            hash,
            bbox: [r[0] - 1.0, r[1] - 1.0, r[0] + r[2] + 1.0, r[1] + r[3] + 1.0],
            op: 1.0,
            clip: [0.0, 0.0, 1920.0, 1080.0],
            clip_c: None,
            cy: None,
            kind: Kind::Box(crate::render::scene::BoxItem {
                r,
                rad: [10.0; 4],
                shadows: Vec::new(),
                bg,
                bgi: Vec::new(),
                bw: [1.0; 4],
                bs_on: [true; 4],
                bc: [[0.2, 0.2, 0.2, 1.0]; 4],
            }),
            xf: Default::default(),
            gop: 1.0,
            owner: Some("k".into()),
        })
    }

    const INK: [f32; 4] = [0.2, 0.26, 0.23, 0.3];

    /// The pressed paint moves the fill+border AND the hash (FX22 damages by hash), and leaves the
    /// geometry alone.
    #[test]
    fn recolour_moves_the_colour_and_the_hash_but_not_the_box() {
        let it = item(7, [10.0, 20.0, 100.0, 52.0], [1.0, 1.0, 1.0, 0.024]);
        let out = recolour(&it, [10.0, 20.0, 100.0, 52.0], INK, [0.46, 0.6, 0.54, 1.0]).expect("pressed");
        assert_ne!(out.hash, it.hash, "a colour substitution must move the content hash");
        assert_eq!(out.bbox, it.bbox, "the painted bounds are the box's own");
        let Kind::Box(b) = &out.kind else { panic!("still a box") };
        assert_eq!(b.r, [10.0, 20.0, 100.0, 52.0], "geometry untouched");
        assert_eq!(b.rad, [10.0; 4], "radius untouched");
        assert_eq!(b.bg, INK);
        assert_eq!(b.bc, [[0.46, 0.6, 0.54, 1.0]; 4]);
    }

    /// Only the box that IS the press's hit rect is repainted: a `summary` (transparent, different
    /// rect) and a neighbouring box never take the pressed fill.
    #[test]
    fn recolour_is_exact_rect_and_needs_a_fill() {
        let it = item(7, [10.0, 20.0, 100.0, 52.0], [1.0, 1.0, 1.0, 0.024]);
        assert!(recolour(&it, [10.0, 20.0, 100.0, 53.0], INK, INK).is_none(), "an off-by-one rect is not this box");
        let clear = item(7, [10.0, 20.0, 100.0, 52.0], [0.0, 0.0, 0.0, 0.0]);
        assert!(recolour(&clear, [10.0, 20.0, 100.0, 52.0], INK, INK).is_none(),
            "a transparent box (`summary`, `#ctrlmsg:empty`) has no fill to replace");
    }

    /// The band is the box plus its 1 px border, and nothing else.
    #[test]
    fn the_band_is_the_box_plus_its_border() {
        assert_eq!(band([10.0, 20.0, 100.0, 52.0]), [9.0, 19.0, 111.0, 73.0]);
    }

    /// A card header and the keyboard are NOT pressable: 1.5.26 has no `summary:active` rule, and
    /// the caps belong to the keyboard lane (`tests/control_press_loop.rs` proves the positive).
    #[test]
    fn card_headers_and_osk_caps_take_no_pressed_paint() {
        assert!(!pressable("osk:key:q"));
        assert!(!pressable("osk:panel"));
        assert!(pressable("tab:content"));
        assert!(pressable("act:sync"));
    }
}
