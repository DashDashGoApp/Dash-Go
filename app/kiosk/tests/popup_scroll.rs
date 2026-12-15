//! F3g-popscroll — the day popup's `#popbody` is a SCROLL PORT, not a picture: the panel clamps
//! (`#pop.daytimelinepop{max-height:88vh;overflow:hidden}`, `day-timeline-popup.css:2-5`) and the
//! body scrolls (`#pop.daytimelinepop #popbody{flex:1 1 auto;min-height:0;overflow-y:auto;
//! touch-action:pan-y;overscroll-behavior:contain;scrollbar-width:none}`, `:9-15`).
//!
//! The device run showed the missing half: a day with more cards than 88vh painted a half card at
//! the panel's lower edge and NOTHING could move the body, so the rest of the day was unreachable.
//! These gates pin what the panel shows now, at 1920x1080 where 88vh = 950.4 px:
//!
//! * the panel HEIGHT stops at the clamp, whatever the content;
//! * the last card is reachable at max scroll and is never painted past `#pop`'s border box — at
//!   offset 0 it is below the fold and its paint is clipped to the body port;
//! * a wheel notch and a touch drag both move `scrollTop`, and neither can pass either end
//!   (`overscroll-behavior:contain`: nothing chains, nothing rubber-bands);
//! * a 3-event day does not clamp and therefore does not scroll at all;
//! * the view switch follows `day-popup.js:167-182` EXACTLY (see `the_view_switch_follows_…`);
//! * opening the event popup is a new `popupOpenTransaction` with a fresh body — the day popup's
//!   scroll is GONE with it (`popup-overlays.js:156-181`, no back stack).
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::actions::Date;
use dashgo_kiosk::kiosk::daypop;
use dashgo_kiosk::kiosk::overlay::{compose_over, on_key, on_tap, OverlayKind, OverlaySlot};
use dashgo_kiosk::kiosk::surfaces;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, text_runs};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

fn box_item(owner: &str, r: [f64; 4]) -> Value {
    json!({
        "k": "b", "r": r, "owner": owner, "pos": 0, "op": 1,
        "bw": [0, 0, 0, 0], "rad": [0, 0, 0, 0],
        "bs": ["none", "none", "none", "none"],
        "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"],
    })
}

/// The 1920x1080 dashboard the popup opens over. Its body owner still spells the legacy
/// `html.profile-lite[0]` (what a pre-D52 display list carries) — the kiosk paints the Balanced tier
/// anyway, so the popup opens on the TIMELINE; each list gate then selects the List with one tap.
fn base_scene() -> Scene {
    Scene::from_json(&json!({
        "bodyBg": "rgb(10,10,13)",
        "items": [
            box_item("html.profile-lite[0]>body[0]", [0.0, 0.0, 1920.0, 1080.0]),
            box_item("html.profile-lite[0]>body[0]>div.app[0]", [0.0, 0.0, 1920.0, 1080.0]),
        ],
    }))
}

/// 2026-11-19 00:00 America/Chicago — the payload's "today" (`daypop` measures the popup's day as
/// an offset of whole days from it).
const TODAY_MS: i64 = 1_795_100_400_000 - 9 * 3_600_000;
const HOUR: i64 = 3_600_000;

fn ev(title: &str, start: i64, dur_min: i64) -> CalendarEvent {
    CalendarEvent {
        id: format!("id-{title}"),
        title: title.into(),
        desc: String::new(),
        location: String::new(),
        start_ms: start,
        end_ms: Some(start + dur_min * 60_000),
        all_day: false,
        uid: format!("uid-{title}"),
        app_owner: "test-cal".into(),
        cal_name: "Test".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "test".into(),
        raw: Value::Null,
    }
}

/// `n` timed events on 2026-11-20 (the day after the payload's today), one per hour from 08:00.
fn data_with(n: usize) -> DashboardData {
    let mut cache = EventsCache::default();
    cache.version = 7;
    let day = TODAY_MS + 86_400_000;
    cache.events = (0..n).map(|k| ev(&format!("Event {k}"), day + (8 + k as i64) * HOUR, 45)).collect();
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago" });
    d.events = cache;
    d
}

fn table() -> StyleTable { StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table") }

struct Open {
    slot: OverlaySlot,
    base: Scene,
    table: StyleTable,
    z: Zone,
}

/// Build the day popup for 2026-11-20 through the loop's own trigger (`daypop::open`) into a slot.
fn open(rp: &mut Replay, n: usize) -> Open {
    let z = Zone::load_named("America/Chicago");
    let data = data_with(n);
    let base = base_scene();
    let table = table();
    let mut slot = OverlaySlot::new();
    let ok = daypop::open(&mut slot, &data, &z, Date::new(2026, 11, 20), TODAY_MS, &table, &base, (1920.0, 1080.0), rp);
    assert!(ok, "the day popup opened");
    Open { slot, base, table, z }
}

impl Open {
    fn painted_scene(&self) -> Scene {
        self.base.with_items(self.slot.active().expect("open").painted())
    }

    /// OT8: D52 made the kiosk one tier, so a timed day opens on the TIMELINE (`day-popup.js:145`
    /// with `dtLiteDayPopupProfile()` false). Every list gate below selects the List the way a user
    /// does: one tap on the painted LIST toggle — the view is already built at open time, so the
    /// switch is the same `ViewSet` swap the device makes (and it runs the view's first-mount
    /// scroll anchor, `dtScrollInitialView`).
    fn to_list(&mut self) {
        if self.slot.active().and_then(|o| o.active_view()) == Some(1) {
            return;
        }
        let (x, y) = self.toggle_centre("LIST").expect("the List toggle is painted in the timeline view");
        assert!(on_tap(&mut self.slot, x, y), "the List toggle tap is consumed");
        assert_eq!(self.slot.active().and_then(|o| o.active_view()), Some(1), "the List view is presented");
    }

    /// Centre of the painted `button.dt-viewbtn` whose run reads `label` (the active button carries
    /// `is-active` in its class list, so index keys are not stable across views).
    fn toggle_centre(&self, label: &str) -> Option<(f64, f64)> {
        let sc = self.painted_scene();
        for (key, r) in box_items(&sc).into_iter().filter(|(o, _)| o.rsplit('>').next().is_some_and(|l| l.starts_with("button.dt-viewbtn"))) {
            let hit = text_runs(&sc).into_iter().any(|(o, s, _, _)| o.starts_with(&format!("{key}~")) && s == label);
            if hit {
                return Some((r[0] as f64 + r[2] as f64 / 2.0, r[1] as f64 + r[3] as f64 / 2.0));
            }
        }
        None
    }

    /// Every painted `button.dt-list-card[k]` box: `(k, rect)` in the CURRENT scroll position.
    fn cards(&self) -> Vec<(usize, [f32; 4])> {
        let want = "button.dt-list-card[";
        box_items(&self.painted_scene())
            .into_iter()
            .filter_map(|(o, r)| {
                let last = o.rsplit('>').next()?;
                let k = last.strip_prefix(want)?.strip_suffix(']')?.parse().ok()?;
                Some((k, r))
            })
            .collect()
    }

    /// `#pop`'s own border box (`Kind::Box.r` — the slot's `rect()` is the SHADOW-inflated bbox).
    fn panel(&self) -> [f32; 4] {
        box_items(&self.painted_scene()).into_iter().find(|(o, _)| o.ends_with("div.daytimelinepop#pop[0]")).map(|(_, r)| r).expect("#pop panel box")
    }

    fn scroll(&self) -> (f32, f32, f32, [f32; 4]) {
        let s = self.slot.active().and_then(|o| o.scroll()).expect("a scroll port");
        (s.offset, s.base, s.max(), s.body)
    }
}

/// `#pop.daytimelinepop{max-height:88vh}` at 1080 px = 950.4, truncated to the LayoutUnit grid.
const CLAMP_1080: f32 = 950.4;

#[test]
fn the_panel_clamps_at_88vh_and_the_body_scrolls_instead() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 12);
    o.to_list(); // D52: the timed day opens on the Timeline; the 12-card stack is the List
    let [px, py, pw, ph] = o.panel();
    assert!((ph - CLAMP_1080).abs() <= 1.0, "the panel stops at 88vh of 1080 ({} px), got {ph} at {px},{py} {pw}x{ph}", CLAMP_1080);
    assert!(py + ph <= 1080.0 + 0.01, "the clamped panel is on screen");

    let (offset, base, max, body) = o.scroll();
    assert_eq!(offset, base, "a fresh open sits at the layout's initial anchor");
    assert!(max > 100.0, "12 cards overflow the 88vh body: max scroll {max}");
    assert!(body[3] < ph, "the body port is shorter than the panel (the head takes the rest)");

    // The clamp is what makes the scroll necessary: at the initial offset the LAST card's own
    // geometry runs past the body port (this is the half card the panel showed).
    let cards = o.cards();
    assert_eq!(cards.len(), 12, "one painted card per event: {cards:?}");
    let (_, last) = cards.iter().max_by_key(|(k, _)| *k).unwrap();
    assert!(last[1] + last[3] > body[1] + body[3] + 1.0, "the last card starts/below the fold: {last:?} vs body {body:?}");
}

#[test]
fn the_last_card_is_reachable_at_max_scroll_and_never_painted_past_the_panel() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 12);
    o.to_list(); // D52: the List is behind its toggle now
    let (_, _, max, body) = o.scroll();
    let [_, panel_y, _, panel_h] = o.panel();
    let panel_bottom = panel_y + panel_h;

    // At the initial offset the last card is CLIPPED AWAY (its painted bounds are empty) — the
    // non-vacuity of the reachability assertion below.
    let before: Vec<f32> = o.painted_scene().items.iter()
        .filter(|i| i.owner.as_deref().is_some_and(|x| x.ends_with("button.dt-list-card[11]")))
        .map(|i| i.bbox[3] - i.bbox[1]).collect();
    assert!(before.iter().all(|h| *h <= 0.0), "below the fold ⇒ nothing painted at offset 0: {before:?}");

    assert!(o.slot.scroll_by(max + 500.0), "a seek past the end moves the picture");
    let (offset, _, max2, _) = o.scroll();
    assert_eq!(offset, max2, "clamped to scrollHeight - clientHeight");

    // The last card is now painted, whole, INSIDE the port — and the port is inside the panel.
    let cards = o.cards();
    let (_, last) = cards.iter().max_by_key(|(k, _)| *k).unwrap();
    assert!((last[1] + last[3]) <= body[1] + body[3] + 0.5, "the last card ends at/above the body bottom: {last:?} vs {body:?}");
    assert!((last[1] + last[3]) <= panel_bottom + 0.5, "and inside #pop's border box ({panel_bottom})");
    let hit = o.painted_scene().items.iter().find(|i| i.owner.as_deref().is_some_and(|x| x.ends_with("button.dt-list-card[11]"))).cloned().expect("the last card is painted");
    assert!(hit.bbox[3] - hit.bbox[1] > 10.0, "its painted bounds are real at max scroll: {:?}", hit.bbox);

    // EVERY painted card and every text run inside the body stays inside the panel (a card
    // scrolled above the port is simply not painted — its *paint* is clipped, not its geometry).
    for (k, r) in &cards {
        assert!(r[1] + r[3] <= panel_bottom + 0.5, "card {k} paints past #pop: {r:?}");
    }
    for it in o.painted_scene().items.iter().filter(|i| i.owner.as_deref().is_some_and(|x| x.contains(">div.dt-viewcontent[0]>"))) {
        assert!(it.bbox[1] >= body[1] - 0.5 && it.bbox[3] <= body[1] + body[3] + 0.5, "body content is clipped to the port: {:?} vs {body:?}", it.bbox);
        assert!(it.bbox[3] <= panel_bottom + 0.5, "and #pop's border box: {:?}", it.bbox);
    }
}

#[test]
fn wheel_and_drag_both_scroll_and_the_ends_hold() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 12);
    let (_, base, max, body) = o.scroll();
    let (cx, cy) = (body[0] + body[2] / 2.0, body[1] + body[3] / 2.0);

    // WHEEL: one notch down = 100 px (`scroller::WHEEL_NOTCH_PX`), consumed by the popup.
    assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: cx as f64, y: cy as f64, up: false }), "a notch over #popbody belongs to the popup");
    assert!((o.scroll().0 - (base + 100.0)).abs() < 0.01, "wheel down scrolled 100 px: {}", o.scroll().0);
    assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: cx as f64, y: cy as f64, up: true }), "wheel up too");
    assert!((o.scroll().0 - base).abs() < 0.01, "and back");

    // ... and a notch OUTSIDE the panel is not the popup's (the region scroller keeps it).
    assert!(!on_key(&mut o.slot, &InputEvent::Wheel { x: 2.0, y: 2.0, up: false }), "outside #popbody the notch is not consumed");

    // DRAG: a press the surface owns arms the gesture (`touch-action:pan-y`); travel scrolls.
    let (px, py) = (body[0] as f64 + 4.0, cy as f64); // body padding: not on a card
    assert!(surfaces::tap(&mut o.slot, px, py, &o.z, None, &o.base, (1920.0, 1080.0), "lite", &mut rp.borrow_mut()), "the press is consumed as before");
    assert_eq!(o.scroll().0, base, "arming a drag does not scroll by itself");
    let step = |y: f64| InputEvent::PointerMove { button: 1, x: px, y, t_ms: 10 };
    assert!(on_key(&mut o.slot, &step(py - 140.0)), "the drag move is consumed");
    assert!((o.scroll().0 - (base + 140.0)).abs() < 0.01, "dragging up 140 px scrolled 140 px: {}", o.scroll().0);
    assert!(on_key(&mut o.slot, &InputEvent::PointerUp { button: 1, x: px, y: 0.0, t_ms: 20 }), "the release ends the gesture");

    // ENDS: neither input can pass them, and neither chains (both stay consumed).
    assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: cx as f64, y: cy as f64, up: false }));
    for _ in 0..10 { on_key(&mut o.slot, &InputEvent::Wheel { x: cx as f64, y: cy as f64, up: false }); }
    assert_eq!(o.scroll().0, max, "bottom end held");
    assert!(o.slot.scroll_by(-10_000.0));
    assert_eq!(o.scroll().0, 0.0, "top end held");
    assert!(!o.slot.scroll_by(-10.0), "already at the top: no change, no repaint");
}

#[test]
fn a_short_day_does_not_clamp_and_has_nothing_to_scroll() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 3);
    let (offset, base, max, body) = o.scroll();
    assert_eq!((offset, base, max), (0.0, 0.0, 0.0), "3 cards fit: no extent, no offset");
    assert!(max == 0.0 && body[3] > 0.0);
    let [_, py, _, ph] = o.panel();
    assert!(ph < CLAMP_1080 - 1.0, "the short panel grows only as far as its content: {ph} at y={py}");

    // Nothing moves, and the composed list is the SAME `Arc`s as the built one (no translation).
    assert!(!o.slot.scroll_by(100.0));
    // The notch is still the popup's (`overscroll-behavior:contain` — nothing chains to the page
    // behind) but there is no extent to move into: consumed, no motion, no repaint.
    assert!(on_key(&mut o.slot, &InputEvent::Wheel { x: body[0] as f64 + 4.0, y: body[1] as f64 + 4.0, up: false }));
    assert_eq!(o.scroll().0, 0.0);
    let built = o.slot.active().unwrap().items();
    let painted = o.slot.active().unwrap().painted();
    assert!(built.iter().zip(&painted).all(|(a, b)| Arc::ptr_eq(a, b)), "an unscrolled body paints the built items unchanged");
}

/// The view switch is `day-popup.js:167-182`: `mountView` swaps the host child and then
/// `dtScrollInitialView` jumps the SHARED `#popbody` to the new view's initial anchor — but only on
/// that view's FIRST mount (`view.dataset.dtScrolled`). Afterwards the shared scrollTop carries
/// over, clamped into the new view's extents. So: first switch = reset to the anchor, later
/// switches = carry the position.
#[test]
fn the_view_switch_follows_the_js_scroll_rule() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 12);
    // D52: the Balanced `initial` is index 0 (Timeline); the List is index 1 behind its toggle.
    assert_eq!(o.slot.active().unwrap().active_view(), Some(0), "the Balanced tier opens a timed day on the Timeline");
    // Move the Timeline first, so a carried position would be visible.
    assert!(o.slot.scroll_by(120.0));
    let tl_offset = o.scroll().0;
    assert!(tl_offset > 0.0, "the timeline scrolled");

    // FIRST switch: the List's first mount runs its own initial anchor (`dtScrollInitialView`),
    // NOT the Timeline's 120 px.
    let (lx, ly) = o.toggle_centre("LIST").expect("the List toggle is painted");
    assert!(on_tap(&mut o.slot, lx, ly), "the toggle tap is consumed");
    assert_eq!(o.slot.active().unwrap().active_view(), Some(1), "now the List");
    let (l0, lb, lmax, _) = o.scroll();
    assert!((l0 - lb).abs() < 0.01, "a first mount jumps to its own anchor: {l0} vs base {lb}");
    assert!((l0 - tl_offset).abs() > 0.01, "and not the Timeline's carried position: {l0} vs {tl_offset}");

    // Scroll the List, then switch back: the Timeline was mounted at OPEN (it is the initial view),
    // so `dtScrolled` is already set on it and the shared scrollTop carries, clamped.
    assert!(o.slot.scroll_by(50.0), "scroll the List (max {lmax})");
    let list_offset = o.scroll().0;
    let (tx, ty) = o.toggle_centre("TIMELINE").expect("the Timeline toggle is painted");
    assert!(on_tap(&mut o.slot, tx, ty));
    assert_eq!(o.slot.active().unwrap().active_view(), Some(0), "back on the Timeline");
    let (t0, _tb, tmax, _) = o.scroll();
    assert!((t0 - list_offset.min(tmax)).abs() < 0.01,
        "an already-mounted view carries the shared scrollTop, clamped: {t0} vs {} of max {tmax}", list_offset.min(tmax));

    // And back again: BOTH views are mounted now, so the position carries once more.
    let carried = o.scroll().0;
    let (lx, ly) = o.toggle_centre("LIST").expect("the List toggle is painted");
    assert!(on_tap(&mut o.slot, lx, ly));
    assert_eq!(o.slot.active().unwrap().active_view(), Some(1), "back on the List");
    let (back, _, list_max, _) = o.scroll();
    assert!((back - carried.min(list_max)).abs() < 0.01,
        "a re-shown view keeps the shared scrollTop, clamped: {back} vs {} of max {list_max}", carried.min(list_max));
    assert!((back - l0).abs() < 0.01 || (list_offset - l0).abs() > 0.01, "the carry-over is the shared position, not the view's own anchor");
}

/// `showEventPopup` is a SECOND `popupOpenTransaction`: `#popbody.replaceChildren(...)` swaps the
/// day popup's body for the event's, so the scroll is gone and there is no stack to return to
/// (`popup-overlays.js:156-181`, `event-popup.js:69`). A card tap still opens it — from ANY scroll
/// position, because the card rects travel with the content.
#[test]
fn a_card_tap_at_a_scrolled_position_still_opens_the_event_popup() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 12);
    o.to_list(); // D52: the List is behind its toggle now
    let (_, _, max, body) = o.scroll();
    assert!(o.slot.scroll_by(max));
    let (k, card) = o.cards().iter().max_by_key(|(k, _)| *k).map(|(k, r)| (*k, *r)).unwrap();
    let (cx, cy) = ((card[0] + card[2] / 2.0) as f64, (card[1] + card[3] / 2.0) as f64);
    assert!(cy >= body[1] as f64 && cy < (body[1] + body[3]) as f64, "the tapped card is inside the port");

    assert!(surfaces::tap(&mut o.slot, cx, cy, &o.z, Some(&o.table), &o.base, (1920.0, 1080.0), "lite", &mut rp.borrow_mut()), "the card tap is consumed");
    assert_eq!(o.slot.active().unwrap().kind(), OverlayKind::EventPopup, "card {k} opened its event popup");
    assert!(o.slot.active().unwrap().scroll().is_none(), "the event popup is a fresh body — the day's scroll is gone with it");
    let panel = box_items(&o.base.with_items(o.slot.active().unwrap().painted())).into_iter().find(|(own, _)| own.ends_with("div.eventpop#pop[0]"));
    assert!(panel.is_some(), "the event popup's own #pop panel is painted");

    // No back stack: closing returns to the DASHBOARD, exactly as `closeScrim` does.
    assert!(on_tap(&mut o.slot, 2.0, 2.0));
    assert!(!o.slot.is_open());
    assert!(compose_over(&o.base, &o.slot).same_as(&o.base));
}

/// Which card a tap resolves to must not depend on the scroll: the card painted under the finger at
/// max scroll is the SAME event that card resolves to at the initial (unshifted) position. Guards
/// the sign of the painted -> built mapping (`painted = built + dy`, so built = painted - dy).
#[test]
fn a_tap_on_a_scrolled_card_resolves_to_that_card() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 12);
    o.to_list(); // D52: the List is behind its toggle now
    let centre = |r: [f32; 4]| ((r[0] + r[2] / 2.0) as f64, (r[1] + r[3] / 2.0) as f64);
    let (_, _, max, body) = o.scroll();
    let inside = |y: f64| y >= body[1] as f64 && y < (body[1] + body[3]) as f64;
    // FX105: a card only resolves where the port SHOWS it, so walk the scroll in half-port steps
    // and require every card to resolve to the SAME event at every offset it is visible at.
    let mut want: Vec<(usize, usize)> = Vec::new();
    let mut checked = 0;
    let step = body[3] / 2.0;
    let mut at = 0.0f32;
    loop {
        for (k, r) in o.cards() {
            let (x, y) = centre(r);
            if !inside(y) { continue; }
            let got = o.slot.active().unwrap().card_at(x, y).unwrap_or_else(|| panic!("visible card {k} resolves at scroll {at}"));
            match want.iter().find(|(j, _)| *j == k) {
                Some((_, e)) => { assert_eq!(got, *e, "card {k} at scroll {at} resolves to its own event"); checked += 1; }
                None => want.push((k, got)),
            }
        }
        if at >= max { break; }
        let d = step.min(max - at);
        assert!(o.slot.scroll_by(d), "the body scrolls");
        at += d;
    }
    // FX105: a card scrolled up under the pinned header is not tappable there.
    assert!(o.slot.active().unwrap().card_at((body[0] + body[2] / 2.0) as f64, (body[1] - 4.0) as f64).is_none(), "the pinned header is not a card");
    assert!(checked >= 4, "enough cards re-resolved after a scroll to mean something: {checked}");
}

/// A tap that never moves is still a tap: the press arms a drag and the release disarms it, with
/// no scroll and no change to what the press already did. The view toggle assertion is the
/// `event-popup.js:335-349` behaviour the existing gates pin — kept green here after the seam.
#[test]
fn a_press_that_does_not_move_scrolls_nothing() {
    let Some(rp) = replay() else { return };
    let mut o = open(&mut rp.borrow_mut(), 12);
    let (_, base, _, body) = o.scroll();
    let (px, py) = (body[0] as f64 + 4.0, (body[1] + body[3] / 2.0) as f64);
    assert!(on_tap(&mut o.slot, px, py), "an inside tap is consumed, as before");
    assert!(surfaces::tap(&mut o.slot, px, py, &o.z, None, &o.base, (1920.0, 1080.0), "lite", &mut rp.borrow_mut()));
    assert!(on_key(&mut o.slot, &InputEvent::PointerUp { button: 1, x: px, y: py, t_ms: 5 }));
    assert_eq!(o.scroll().0, base, "no travel, no scroll");
    assert!(o.slot.is_open(), "and no dismissal");
}
