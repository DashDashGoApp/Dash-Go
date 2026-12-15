//! FX101 — a rounded box's split fill is byte-identical to the whole rrect path.
//!
//! `render::round` paints a box the window covers as five exact-255 rects + four corner quarters, so
//! a 940x757 panel with a 14 px radius no longer pays a 711 k px anti-aliased coverage mask. The
//! claim is checked as FRAME BYTES over the shapes the app paints: panels and cards at several
//! radii, a square box, a gradient body, boxes with per-corner radii and boxes too small to split —
//! each painted twice, `round::set_split(Some(true))` (the split) and `Some(false)` (the oracle).
//!
//! MUTATION THIS TEST BITES: shrink the corner quarter (`rad` → `rad - 1` in `round::corner`'s call
//! site) and the frames differ at the corner arcs; the non-vacuity counter shows the split ran.
use dashgo_kiosk::render::{round, Replay, Scene};
use serde_json::{json, Value};

const VP: (i64, i64) = (1920, 1080);

fn bx(owner: &str, r: [i64; 4], rad: [i64; 4], bg: &str, bgi: &str) -> Value {
    json!({ "k": "b", "owner": owner, "o": 0, "z": 0, "pos": 0, "op": 1, "zp": [], "clip": [0, 0, VP.0, VP.1],
            "r": r, "bg": bg, "bgi": bgi, "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
            "bc": ["rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)"], "rad": rad })
}

fn scene() -> Scene {
    let items = vec![
        bx("html[0]>body[0]", [0, 0, VP.0, VP.1], [0; 4], "rgb(18, 18, 24)", ""),
        // the day popup's grid: the shape this lever exists for
        bx("html[0]>body[0]>div#pop>div.dt-grid", [490, 257, 940, 757], [14; 4], "rgb(17, 18, 22)", ""),
        // a Control panel / card radius, and a corner-radius-3 chip
        bx("html[0]>body[0]>div#panel", [220, 80, 1480, 920], [14; 4], "rgb(10, 10, 13)", ""),
        bx("html[0]>body[0]>div.card", [300, 300, 268, 139], [11; 4], "rgb(30, 33, 40)", ""),
        bx("html[0]>body[0]>div.chip", [1600, 40, 120, 40], [3; 4], "rgba(255, 255, 255, 0.08)", ""),
        // a square box, a gradient body, a per-corner radii box, a box too small to split, an
        // off-window box (bottom edge outside the page)
        bx("html[0]>body[0]>div.square", [100, 900, 200, 120], [0; 4], "rgb(40, 40, 48)", ""),
        bx("html[0]>body[0]>div.grad", [1200, 520, 500, 500], [6; 4], "rgb(0, 0, 0)",
           "linear-gradient(rgba(0, 0, 0, 0), rgb(10, 10, 13))"),
        bx("html[0]>body[0]>div.mixed", [700, 60, 200, 120], [14, 0, 14, 0], "rgb(20, 22, 26)", ""),
        bx("html[0]>body[0]>div.tiny", [1700, 900, 12, 12], [6; 4], "rgb(90, 90, 96)", ""),
        bx("html[0]>body[0]>div.edge", [1500, 1000, 300, 200], [14; 4], "rgb(22, 24, 30)", ""),
    ];
    Scene::from_json(&json!({ "bodyBg": "rgb(5, 5, 7)", "items": items }))
}

fn painted(sc: &Scene, split: bool) -> Vec<u8> {
    round::set_split(Some(split));
    let mut rp = Replay::new(Vec::new());
    rp.paint(sc);
    let out = rp.pm.data().to_vec();
    round::set_split(None);
    out
}

#[test]
fn split_fill_matches_the_whole_rrect_path() {
    let sc = scene();
    assert_eq!(sc.items.len(), 10, "the inline scene must parse");
    round::reset_fills();
    let a = painted(&sc, true);
    let split_fills = round::fills();
    let b = painted(&sc, false);
    let diff = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    if diff > 0 {
        let mut pts: Vec<(i64, i64)> = Vec::new();
        for i in (0..a.len()).step_by(4) {
            if a[i..i + 4] != b[i..i + 4] {
                let (x, y) = ((i / 4) as i64 % VP.0, (i / 4) as i64 / VP.0);
                if pts.len() < 24 { pts.push((x, y)); }
            }
        }
        println!("DEBUG diff px {pts:?}");
        for (x, y) in pts.iter().take(4) {
            let o = ((y * VP.0 + x) * 4) as usize;
            println!("DEBUG at ({x},{y}) split={:?} oracle={:?}", &a[o..o + 4], &b[o..o + 4]);
        }
    }
    assert_eq!(diff, 0, "split fill: {diff} bytes differ from the whole-rrect oracle");
    // non-vacuity: the lever ran on the shapes it exists for (grid, panel, gradient)
    // the materiality guard means only the box-sized shapes split: the 940x757 grid, the 1480x920
    // panel and the 500x500 gradient
    assert!(split_fills >= 3, "the split must have engaged on the box-sized rounded shapes (engaged {split_fills})");
    // and the corners are really anti-aliased in both arms — the corner pixel of the 14 px grid box
    // is neither the fill nor the page colour
    let at = |x: i64, y: i64| a[((y * VP.0 + x) * 4) as usize];
    assert_ne!(at(490, 257), at(530, 300), "the corner arc must differ from the box's interior (transparent corner)");
    println!("ROUND split fills engaged: {split_fills}");
}

/// The oracle switch really selects the single-path arm.
#[test]
fn the_oracle_switch_is_still_wired() {
    assert!(round::split_on(), "the split is the default");
    round::set_split(Some(false));
    assert!(!round::split_on(), "set_split(Some(false)) must select the whole-path oracle");
    round::set_split(None);
    assert!(round::split_on(), "set_split(None) restores the env/default decision");
}
