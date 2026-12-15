//! FX26g — the OPEN-card height PROBE runs in the DRY painter, and it runs ONCE per pass.
//!
//! `control::build` lays the page out twice (`control.rs`: a MEASURING pass at the gutter-free
//! width decides the 10 px scrollbar, then the PAINTING pass). Three things must hold, and each one
//! is what a regression would break:
//! * inside the measuring pass a card's body runs ONCE — the frame height comes from that one run,
//!   and `section`'s second (paint) call emits nothing and returns a height nobody read (FX26g
//!   removed that call: it was the same layout a second time);
//! * a measuring pass emits NOTHING — zero items, zero hit records, zero owner keys, zero run
//!   seams, zero card frames (the whole point of `Painter::dry`; the mutation that re-introduces a
//!   full throwaway build in the open path turns this RED);
//! * the frame it derives is byte-identical to the painted one, which is what lets the SECOND pass
//!   trust the same arithmetic.
use std::cell::Cell;

use crate::render::Replay;

use super::super::control_style::{font, style};
use super::super::control_overview::{section, SEC_BODY_TOP, SEC_CLOSED, SEC_TAIL};
use super::Painter;

const PAGE: [f64; 4] = [100.0, 200.0, 1400.0, 700.0];
/// The card's top in PAGE coordinates.
const Y: f64 = 12.0;
/// What the probed body reports.
const BODY_H: f64 = 120.0;

/// The card body the probe measures: one box, one run and one hit — the three emissions the dry
/// painter must suppress, so the test would see them if suppression ever stopped working.
fn paint_one(p: &mut Painter, top: f64) -> f64 {
    let st = style("rgb(10, 10, 13)", "", 1.0, "rgb(48, 50, 57)", 8.0, "", "rgb(232, 232, 234)", font("Libre Franklin", 15.0, "400", 0.0));
    p.boxy([PAGE[0] + 30.0, top, 400.0, 60.0], &st, "t>div.tile[0]");
    p.run([PAGE[0] + 40.0, top + 10.0, 300.0, 18.0], "Gauge 12 files", &st, "t>div.tile[0]~t0");
    p.hit([PAGE[0] + 30.0, top, 400.0, 60.0], "t:tile");
    BODY_H
}

fn painter<'a>(rp: &'a mut Replay, dry: bool) -> Painter<'a> {
    let shell = std::sync::Arc::new(super::super::control_shell_tokens::shell_tokens(&crate::visual::palette::Palette::from_theme("basic"), "basic"));
    Painter {
        t: shell,
        b: super::super::Builder::new(1920.0, 1080.0),
        rp,
        keys: Vec::new(),
        hits: Vec::new(),
        page_hits: Default::default(),
        cards: Vec::new(),
        runs: Vec::new(),
        dry,
        inert: false,
        clip: None,
        wrap_memo: Default::default(),
        scratch: None,
    }
}

#[test]
fn a_measuring_pass_emits_nothing_and_the_probe_runs_the_body_once() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(crate::render::load_faces(&dir));
    let n = Cell::new(0u32);
    let mut body = |p: &mut Painter, top: f64| {
        n.set(n.get() + 1);
        paint_one(p, top)
    };

    // MEASURING pass (`p.dry` already set, exactly as `control::build`'s extent pass runs).
    let mut p = painter(&mut rp, true);
    let key = "html[0]>body[0]>div#ctrl[6]>div#ctrlpanel[0]>div.ctrlmain[4]>div.ctrlpage[0]>details.ctrlsec[0]";
    let h_dry = section(&mut p, "Device status", key, "status", PAGE, Y, true, "full", &mut body);
    assert_eq!(n.get(), 1, "the measuring pass ran the open body {} times — the probe measures once", n.get());
    assert_eq!(p.b.items.len(), 0, "the measuring pass emitted {} items (dry must emit none)", p.b.items.len());
    assert!(p.hits.is_empty(), "the measuring pass recorded {} hit boxes", p.hits.len());
    assert!(p.keys.is_empty(), "the measuring pass registered {} owner keys", p.keys.len());
    assert!(p.runs.is_empty(), "the measuring pass recorded {} run seams", p.runs.len());
    assert!(p.cards.is_empty(), "the measuring pass published {} card frames", p.cards.len());

    // PAINTING pass (`p.dry` false): the probe runs once more, then the body runs FOR REAL — and
    // the frame the paint derives is the frame the measuring pass derived.
    let mut p = painter(&mut rp, false);
    let h_paint = section(&mut p, "Device status", key, "status", PAGE, Y, true, "full", &mut body);
    assert_eq!(n.get(), 3, "an open card must run its body 1x per pass + 1 paint (got {} runs)", n.get());
    assert_eq!(h_dry, h_paint, "the probe and the paint derived different frames");
    // `section` returns the NEXT card top: y + frame, and frame = body top + body + tail.
    assert_eq!(h_dry, Y + SEC_BODY_TOP + BODY_H + SEC_TAIL, "the frame is body top + body + tail");
    assert!(p.b.items.len() >= 4, "the painting pass emitted {} items (non-vacuity)", p.b.items.len());
    // the card header + the body's own `t:tile`.
    assert_eq!(p.hits.len(), 2, "the painting pass must record the card header and the body hit");
    assert_eq!(p.cards.len(), 1, "the painting pass publishes exactly one card frame");

    // A CLOSED card: no body run at all, and the constant frame.
    let n2 = Cell::new(0u32);
    let mut body2 = |p: &mut Painter, top: f64| {
        n2.set(n2.get() + 1);
        paint_one(p, top)
    };
    let mut p = painter(&mut rp, true);
    let h_closed = section(&mut p, "Device status", key, "status", PAGE, Y, false, "full", &mut body2);
    assert_eq!(n2.get(), 0, "a closed card ran its body");
    assert_eq!(h_closed, Y + SEC_CLOSED);
}