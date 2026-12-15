#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX26d — the CLOSED-card pixel walk.
//!
//! A closed `details.ctrlsec` with a body used to paint that body inside the card and clip it to
//! the card's frame (`SEC_CLOSED` 102) while the body's content top is `SEC_BODY_TOP_CLOSED` 89 —
//! a 13 px window in which the body's FIRST row showed through the card's own bottom padding (half
//! a group label, or the rounded top edge of a tile). The reference's closed `<details>` lays the
//! content out and then paint-suppresses it, so nothing of the body may reach the frame at all.
//!
//! This gate is a DIFF WALK over one closed card's region per page: every pixel ROW of the card is
//! hashed (FNV-1a over the interior span `x0+2 .. x1-2`) and compared with the row digests the
//! PRE-FIX build produced (`BASE_*` below, generated on `05517a1` with the body items the port
//! painted then). Outside the 13 px band a row must be byte-identical; inside the band it may
//! differ — and, because the band is now nothing but the card's own fill over the panel, it must be
//! a FLAT row (no ink at all). At least one band row must differ per leaking card, so a silent
//! regression (the strip coming back) and a silent no-op (the fix not doing anything) both fail.
//!
//! Re-blessing — a MECHANICAL recipe, because the digests are a WITNESS of the pre-suppression
//! world and must never be re-derived from the tree under test. Whenever something outside the
//! closed-body rule moves these cards' pixels (a panel fill, a summary/border slot, a font), the
//! `BASE_*` arrays have to be regenerated on the CORRECTED world with the suppression temporarily
//! undone:
//!
//! 1. keep every other fix in place (this is the world the owner sees: `#ctrlpanel` flat at both
//!    tiers, the card's own frame and summary as shipped);
//! 2. in `src/scene_build/control_overview.rs::section` SCRATCH-REVERT FX26d — restore
//!    `let top = y + if open { SEC_BODY_TOP } else { SEC_BODY_TOP_CLOSED };` and the closed arm
//!    `p.b.push_clip([page[0], y, page[2], h]); p.inert = true; let _ = body(p, top); p.inert =
//!    false; p.b.pop_clip();` (nothing else — the card frame stays `SEC_CLOSED`);
//! 3. rebuild and run ONLY the generator, then paste its four arrays over `BASE_*`:
//!    `DASHGO_CLOSED_BAND_GEN=1 DASHGO_KIOSK_FONTS=… cargo test --release --test
//!    control_closed_band gen_base_arrays -- --nocapture`
//!    (it prints the `const BASE_…: [u64; 102]` literals plus the card frame / row span each one
//!    was taken from, so the header comment above each array can be refreshed the same way);
//! 4. REMOVE the scratch revert and re-run the gate: every row outside the band must be
//!    byte-identical to the new base, at least one band row must still differ per leaking card
//!    (non-vacuity), and the `QA` control must be identical everywhere.
//!
//! Steps 2 and 4 must never be committed together: the arrays are only honest while the tree that
//! produced them paints the closed body, and only useful while the tree that reads them does not.

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use tiny_skia::Pixmap;

#[path = "control_unit/mod.rs"]
mod control_unit;

/// A closed card's body content top inside its own frame (`SEC_BODY_TOP_CLOSED`, measured against
/// `fixtures/visual/scenes/*.json`): the frame is 102, so rows 89..102 are the leaked band.
const BAND_TOP: usize = 89;
const CARD_H: usize = 102;

/// One witnessed closed card: the capture unit, the card's hit tag in `ControlBuild::cards`, the
/// owner-path suffix of that card's `div.ctrlsecbody` (nothing under it may be painted), and
/// whether the reference's band was actually VISIBLE (a band scrolled out of the page port is
/// clipped away by the port, so those rows cannot change — `QA` is that control).
struct Case {
    scene: &'static str,
    tag: &'static str,
    body: &'static str,
    leaked: bool,
    /// The `BASE_*` const these rows are witnessed against (also the name the generator prints).
    name: &'static str,
    base: &'static [u64; 102],
}

const CASES: [Case; 4] = [
    // Overview, the Device-status card closed by the Health-check unit: the band showed half of the
    // first group's `NETWORK` label (ink 42-51 px wide at x=370..439, rows 361-370).
    Case { scene: "controlhealth", tag: "sec:status", body: "details.ctrlsec[0]>div.ctrlsecbody", leaked: true, name: "BASE_STATUS", base: &BASE_STATUS },
    // Overview, Health check closed on the plain Overview unit: the band showed the
    // `.actiongroup.doctor-overview-actions` head's 1 px border, its fill and its title ink.
    Case { scene: "control", tag: "sec:health", body: "details.ctrlsec[1]>div.ctrlsecbody", leaked: true, name: "BASE_HEALTH", base: &BASE_HEALTH },
    // Overview, Quick actions closed: its band sits BELOW the page port (the card's bottom 21 px are
    // scrolled out), so the port's clip already hid the strip — the control that proves the fix
    // does not touch a card whose band cannot show.
    Case { scene: "control", tag: "sec:qa", body: "details.ctrlsec.ctrlsec-actions[2]>div.ctrlsecbody", leaked: false, name: "BASE_QA", base: &BASE_QA },
    // System, the Power & updates card (not `data-lazy`, so it has a body while closed): the band
    // showed a `.ctrlstate` tile's top border, its fill and its first label's ink.
    Case { scene: "controlsyspower", tag: "sec:5", body: "details.ctrlsec.ctrlsec-power[5]>div.ctrlsecbody", leaked: true, name: "BASE_POWER", base: &BASE_POWER },
];

fn px(pm: &Pixmap, x: usize, y: usize) -> [u8; 4] {
    let i = (y * pm.width() as usize + x) * 4;
    let d = pm.data();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

/// FNV-1a over the row's RGBA in `x0..x1` — the same hash `tests/refresh_sections.rs` uses for a
/// whole frame, narrowed to one card row.
fn row_digest(pm: &Pixmap, y: usize, x0: usize, x1: usize) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in x0..x1 {
        for b in px(pm, x, y) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

/// The frame the port presents for one unit: the capture's non-console items (the dashboard behind
/// the scrim) plus every item `control::build` produced — the same composition `tests/button_ink.rs`
/// rasterises, so this walk scores the pixels the owner sees.
fn frame(u: &control_unit::Unit, rp: &mut Replay) -> (control::ControlBuild, Pixmap) {
    let (b, cap) = control_unit::build_unit(u, rp);
    let base = Scene::from_json(&cap);
    let mut items: Vec<_> = base.items.iter().filter(|i| !i.owner.as_deref().is_some_and(|o| o.contains("#ctrl"))).cloned().collect();
    items.extend(b.items.iter().cloned());
    rp.paint(&base.with_items(items));
    (b, rp.pm.clone())
}

use dashgo_kiosk::scene_build::control;

#[test]
fn a_closed_card_paints_nothing_but_its_own_frame() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only control gate)");
        return;
    };
    let mut rows_walked = 0usize;
    let mut report = Vec::new();
    for c in CASES.iter() {
        let u = control_unit::UNITS.iter().find(|u| u.scene == c.scene && u.wh == "1920x1080").expect("unit");
        let mut rp = Replay::new(load_faces(&dir));
        let (b, pm) = frame(u, &mut rp);
        // The card's frame, as the port painted it — the region this walk owns.
        let Some((_, card)) = b.cards.iter().find(|(t, _)| t == c.tag) else {
            report.push(format!("{} {}: no card frame", c.scene, c.tag));
            continue;
        };
        let card = *card;
        assert!((card[3] - CARD_H as f64).abs() < 0.01, "{} {}: a CLOSED card is {} px, port painted {}", c.scene, c.tag, CARD_H, card[3]);
        // (a) NOTHING of the body may be painted: no box, no run, no key under `div.ctrlsecbody`.
        let painted: Vec<&str> = b.items.iter().filter_map(|i| i.owner.as_deref()).filter(|o| o.contains(c.body)).collect();
        if !painted.is_empty() {
            report.push(format!("{} {}: closed body paints {} items, e.g. {}", c.scene, c.tag, painted.len(), painted[0]));
        }
        // (b) the diff walk over the card region.
        let x0 = card[0].ceil() as usize + 2;
        let x1 = (card[0] + card[2]).floor() as usize - 2;
        let y0 = card[1].ceil() as usize;
        let mut recomputed = Vec::new();
        let mut band_changed = 0usize;
        for r in 0..CARD_H {
            let y = y0 + r;
            let d = row_digest(&pm, y, x0, x1);
            recomputed.push(d);
            rows_walked += 1;
            if r < BAND_TOP {
                if d != c.base[r] {
                    let first = (x0..x1).find(|&x| px(&pm, x, y) != px(&pm, x0, y));
                    report.push(format!("{} {}: row {r} (y={y}) changed OUTSIDE the {BAND_TOP}-{CARD_H} px band (first non-flat x {first:?})", c.scene, c.tag));
                }
                continue;
            }
            if r == BAND_TOP || r < CARD_H - 1 {
                // Inside the band and above the card's own bottom border: the row must be FLAT —
                // the card's fill over the panel, no body ink, no tile edge. The span skips the
                // card's own 14 px corner radius (the rounded fill legitimately varies there).
                let (u0, u1) = (card[0].ceil() as usize + 16, (card[0] + card[2]).floor() as usize - 16);
                let first = px(&pm, u0, y);
                if let Some(x) = (u0..u1).find(|&x| px(&pm, x, y) != first) {
                    report.push(format!(
                        "{} {}: row {r} (y={y}) is NOT flat inside the leaked band: x={x} {:?} vs x={u0} {first:?}",
                        c.scene, c.tag, px(&pm, x, y)
                    ));
                }
            }
            if d != c.base[r] {
                band_changed += 1;
            }
        }
        // (c) non-vacuity: a card whose band showed must have CHANGED there, and a card whose band
        // was clipped must be untouched everywhere.
        if c.leaked {
            if band_changed == 0 {
                report.push(format!("{} {}: no band row changed — the strip never existed or is back", c.scene, c.tag));
            }
        } else if recomputed != c.base.to_vec() {
            report.push(format!("{} {}: the whole card region moved, but its band is clipped and cannot show", c.scene, c.tag));
        }
        eprintln!("{} {}: card {card:?}, {band_changed} band rows changed", c.scene, c.tag);
        if !report.is_empty() {
            eprintln!("  recomputed rows for {}: {recomputed:?}", c.tag);
        }
    }
    for l in &report {
        eprintln!("{l}");
    }
    assert!(report.is_empty(), "{} closed-card pixel rows disagree with the pre-fix frame", report.len());
    assert!(rows_walked == 4 * CARD_H, "non-vacuity: walked {rows_walked} rows");
}

/// The PRE-SUPPRESSION witnesses. Each array is the per-row digest of that card's interior in the
/// world that still PAINTED a closed card's body (clipped + inert — FX26d's scratch revert), on top
/// of every other fix in the tree when it was taken (FX26j: `#ctrlpanel` flat at BOTH tiers, the
/// `[open]` summary rule on border-bottom). They are evidence, never a mirror of the tree under
/// test — regenerate them only by the recipe in the module doc.
/// BASE `controlhealth sec:status` — BASE_STATUS  card [263.0, 270.0, 1404.0, 102.0]  rows 270..372 x 265..1665
/// // BASE `controlhealth sec:status` — BASE_STATUS  card [263.0, 266.0, 1404.0, 102.0]  rows 266..368 x 265..1665
const BASE_STATUS: [u64; 102] = [
    0x8d33781083d43eb4, 0x0d0732b0da9f9acd, 0x12054e4d792b8bed, 0x524a042e80f684b2, 0x6b19309edaec6f8e, 0xc8c41a3ff9965fe9,
    0x60b4f72fe91a68f5, 0x197b40d172efa8b1, 0x39603bc90c7e4c99, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0x08cb859dfb7d2e6c,
    0x1e3ae2ceb8548aed, 0xc934901eec59495d, 0x8778ad845e423bed, 0xdb28d79e1e7de505, 0x0141f4fac0939c69, 0x3632f398cd4f5338,
    0x56f623c0665050b9, 0x1924920aeb8409ed, 0xb12b3f60888f2ca2, 0x2d774588ba71bcf3, 0x773f78de614cc90c, 0xc144d05564dad83d,
    0xbf2692e5f819d68b, 0x61d8ae5e14fa1e0b, 0x30671e7449553f28, 0xa4e8189115834aaf, 0xb21fe03f5a9830e7, 0xe72506afff3418ce,
    0x046344c393a78c61, 0xb87278195b0594cf, 0x667cae4442d7a839, 0x4bc4a5afe8997605, 0x43597b751a7f4b5d, 0xadaa47729efbdfc1,
    0x113cecb9794bf81f, 0x4f3e62dd932b3cb9, 0xa3725ed5b0ddfebd, 0x307186dd1ef6ec31, 0x307186dd1ef6ec31, 0x307186dd1ef6ec31,
    0x307186dd1ef6ec31, 0x307186dd1ef6ec31, 0x307186dd1ef6ec31, 0x307186dd1ef6ec31, 0x1924920aeb8409ed, 0x56f623c0665050b9,
    0x3632f398cd4f5338, 0x0141f4fac0939c69, 0xdb28d79e1e7de505, 0x8778ad845e423bed, 0x17b7e9567a1a1211, 0x1e3ae2ceb8548aed,
    0x1f6e821cd79a65a5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0x364249f1c6aa4835, 0xa0beb2d098bbd672, 0xd4f23b7ddb6606d0, 0x6eeb577c8a407997, 0xa490a0b3332520eb,
    0x2aaf6a7d615fa4b2, 0x46ffd76709f07be4, 0x52aaea90b1ba51f3, 0x055580795870ee50, 0xe7bb1319e1adfa01, 0x055c4800fb268789,
];

/// BASE `control sec:health` — BASE_HEALTH  card [263.0, 777.6, 1394.0, 102.0]  rows 778..880 x 265..1655
/// // BASE `control sec:health` — BASE_HEALTH  card [263.0, 772.6, 1394.0, 102.0]  rows 773..875 x 265..1655
const BASE_HEALTH: [u64; 102] = [
    0xdc6908328a9da430, 0x5a6749874cee3ad9, 0x464e706396f1b051, 0x663b908b343ce3de, 0x516fc57be37520d2, 0xf8887b90399ca905,
    0x562b6486836d9fb9, 0xecffb3f051c2083d, 0xeeeb82539225e575, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0x3b35ba127608b1a0,
    0x4415dbd9c8e5a429, 0x20c546abccb68d39, 0xffd76b1f9a40ac89, 0xa87f5de0871432b1, 0x572bf173a434cd75, 0xbaa38c0fc5ccd41c,
    0xa7540cd9ffa193a6, 0xe489a6488d1ad85f, 0xada2cdb122949088, 0x7dd3c80668450009, 0xff88f336c8acffb7, 0xd17e74bf404f0f07,
    0xd11323ed46c2371c, 0xf61b0fd8c2e90de3, 0xbe2547dea8790c07, 0x711dc8a1dfc555af, 0x7f182768f35ca70b, 0x7c565d66103922cb,
    0x15b1aca306918eb3, 0x6cf2977287913590, 0x8d64b426d463bfff, 0xc2f9a6135217d1a0, 0xc4b29c640ebaf51a, 0xbc6688f2343de153,
    0x98d08c04423d0a3b, 0x285f479bbbd5a815, 0x5020416c971c6c9d, 0x5020416c971c6c9d, 0x5020416c971c6c9d, 0x5020416c971c6c9d,
    0x5020416c971c6c9d, 0x5020416c971c6c9d, 0x5020416c971c6c9d, 0x5020416c971c6c9d, 0xe83d1694d310a6e9, 0xcb0e4227e1887d15,
    0xbaa38c0fc5ccd41c, 0x572bf173a434cd75, 0xa87f5de0871432b1, 0xffd76b1f9a40ac89, 0x98fcea006565bf1d, 0x4415dbd9c8e5a429,
    0xbea7d14c9be296d1, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xc4647c4efed39596,
    0x87b11893ec27c875, 0x45a0a55fdab7437d, 0x6e2b99d717c07e3a, 0x97002d1de250e716, 0x4daddff036d6c4ba, 0xa867feacb376d5f1,
    0xc0c8f5267760dc78, 0x0bd93644db16e6e2, 0xd9fab6619ded0992, 0xdfbf89ab4c95d2b0, 0xea003ef07285c754, 0x7cfea2665fae6e4d,
];

/// BASE `control sec:qa` — BASE_QA  card [263.0, 891.6, 1394.0, 102.0]  rows 892..994 x 265..1655
/// // BASE `control sec:qa` — BASE_QA  card [263.0, 886.6, 1394.0, 102.0]  rows 887..989 x 265..1655
const BASE_QA: [u64; 102] = [
    0xdc6908328a9da430, 0x5a6749874cee3ad9, 0x464e706396f1b051, 0x663b908b343ce3de, 0x516fc57be37520d2, 0xf8887b90399ca905,
    0x562b6486836d9fb9, 0xecffb3f051c2083d, 0xeeeb82539225e575, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0x3b35ba127608b1a0,
    0x4415dbd9c8e5a429, 0x20c546abccb68d39, 0xffd76b1f9a40ac89, 0xa87f5de0871432b1, 0x572bf173a434cd75, 0xbaa38c0fc5ccd41c,
    0xa7540cd9ffa193a6, 0xe489a6488d1ad85f, 0xada2cdb122949088, 0x7dd3c80668450009, 0xff88f336c8acffb7, 0xd17e74bf404f0f07,
    0xd11323ed46c2371c, 0xf61b0fd8c2e90de3, 0xbe2547dea8790c07, 0x6c81b2656c15a584, 0xbd712ba532ec74af, 0x249fb80f36407d69,
    0x4fb231f02e2c7f9a, 0x218058d4b1ca99df, 0x188b7cea67a766ec, 0x2efaf09afcb72b3f, 0x598380524ee48dbe, 0x81cc7115a9d965f5,
    0xab7df3154912aa50, 0xca741fc8a953288c, 0xb5690ffd7bf5d9bc, 0xa661e5ade3538f6e, 0x5020416c971c6c9d, 0x5020416c971c6c9d,
    0x5020416c971c6c9d, 0x5020416c971c6c9d, 0x5020416c971c6c9d, 0x5020416c971c6c9d, 0xe83d1694d310a6e9, 0xcb0e4227e1887d15,
    0xbaa38c0fc5ccd41c, 0x572bf173a434cd75, 0xa87f5de0871432b1, 0xffd76b1f9a40ac89, 0x98fcea006565bf1d, 0x4415dbd9c8e5a429,
    0xbea7d14c9be296d1, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561, 0xec451559bca43561,
    0xec451559bca43561, 0xec451559bca43561, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25,
    0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25,
    0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25, 0xa6705310f06efc25,
];

/// BASE `controlsyspower sec:5` — BASE_POWER  card [263.0, 828.0, 1404.0, 102.0]  rows 828..930 x 265..1665
/// // BASE `controlsyspower sec:5` — BASE_POWER  card [263.0, 824.0, 1404.0, 102.0]  rows 824..926 x 265..1665
const BASE_POWER: [u64; 102] = [
    0x8d33781083d43eb4, 0x0d0732b0da9f9acd, 0x12054e4d792b8bed, 0x524a042e80f684b2, 0x6b19309edaec6f8e, 0xc8c41a3ff9965fe9,
    0x60b4f72fe91a68f5, 0x197b40d172efa8b1, 0x39603bc90c7e4c99, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0x08cb859dfb7d2e6c,
    0x1e3ae2ceb8548aed, 0xc934901eec59495d, 0x8778ad845e423bed, 0xdb28d79e1e7de505, 0x0141f4fac0939c69, 0x3632f398cd4f5338,
    0x56f623c0665050b9, 0x1924920aeb8409ed, 0xb12b3f60888f2ca2, 0x2d774588ba71bcf3, 0x773f78de614cc90c, 0xc144d05564dad83d,
    0xbf2692e5f819d68b, 0x61d8ae5e14fa1e0b, 0x30671e7449553f28, 0xa4e8189115834aaf, 0x4de80a6fe8b98309, 0xb3c7a121861e1553,
    0x8b05db6af2e2993f, 0x2c597268bb0b3377, 0x24ab86bc0b3b5468, 0x7c8eb0afe33d525b, 0x90db33225a4bdecc, 0xdf37ab6e6d5bb151,
    0x1c2ba42abc7227eb, 0xb97aa3d305917146, 0x17b83e99d092d64c, 0x86b84d4b293bd692, 0xac4b84ed93b4aa93, 0x307186dd1ef6ec31,
    0x307186dd1ef6ec31, 0x307186dd1ef6ec31, 0x307186dd1ef6ec31, 0x307186dd1ef6ec31, 0x1924920aeb8409ed, 0x56f623c0665050b9,
    0x3632f398cd4f5338, 0x0141f4fac0939c69, 0xdb28d79e1e7de505, 0x8778ad845e423bed, 0x17b7e9567a1a1211, 0x1e3ae2ceb8548aed,
    0x1f6e821cd79a65a5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5,
    0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0xd556ebc04227c7b5, 0x22ac5d86525cc3be,
    0xe56d73c0da8070e1, 0x76aa065df413db59, 0xb372b90e1b9ebc42, 0xa8a7e7ee4fb23986, 0x2cee4f9a3bbfad7e, 0xe44bfb41dfd9280d,
    0xef5cc80364bfc69c, 0xe179ad4986e7d95e, 0xd8d8c95a39c9e436, 0x9ec5308886153e1c, 0x25ecf04d7b493500, 0x0f89c749d9d42a39,
];

/// THE GENERATOR — run only as step 3 of the re-blessing recipe in the module doc, with the FX26d
/// suppression SCRATCH-REVERTED (so the frames it measures are the pre-suppression world) and every
/// other fix in the tree. It asserts nothing: it prints the four `BASE_*` literals plus the card
/// frame and row span each was taken from. Without `DASHGO_CLOSED_BAND_GEN` it is a silent skip, so
/// it can never bless a tree by accident.
#[test]
fn gen_base_arrays() {
    if std::env::var("DASHGO_CLOSED_BAND_GEN").is_err() {
        eprintln!("SKIP: DASHGO_CLOSED_BAND_GEN not set (this test only PRINTS the BASE arrays)");
        return;
    }
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS is required to generate");
    for c in CASES.iter() {
        let u = control_unit::UNITS.iter().find(|u| u.scene == c.scene && u.wh == "1920x1080").expect("unit");
        let mut rp = Replay::new(load_faces(&dir));
        let (b, pm) = frame(u, &mut rp);
        let (_, card) = b.cards.iter().find(|(t, _)| t == c.tag).expect("the card frame");
        let card = *card;
        let x0 = card[0].ceil() as usize + 2;
        let x1 = (card[0] + card[2]).floor() as usize - 2;
        let y0 = card[1].ceil() as usize;
        println!("// BASE `{} {}` — {}  card {:?}  rows {}..{} x {}..{}", c.scene, c.tag, c.name, card, y0, y0 + CARD_H, x0, x1);
        println!("const {}: [u64; {}] = [", c.name, CARD_H);
        for r in 0..CARD_H {
            if r % 6 == 0 { print!("    "); }
            print!("{:#018x},", row_digest(&pm, y0 + r, x0, x1));
            if r % 6 == 5 || r == CARD_H - 1 { println!(); } else { print!(" "); }
        }
        println!("];");
        println!();
    }
}
