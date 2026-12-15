//! FX100 gate — `kiosk::scene_index`'s memo answers exactly what a fresh walk answers.
//!
//! The memo re-uses an item's answer bits while the scene holds the SAME `Arc` at that slot and
//! re-classifies everything else. These tests drive it through every way the loop changes a scene
//! between frames — a slot replaced in place (the clock tick), items appended and truncated (a
//! surface opening and closing), a reorder, two scenes alternating (base and composed), a scene
//! dropped and a new one allocated — and compare against `classify` run fresh over every item, and
//! `calendar_home_top` against the pre-FX100 full walk `calendar_home_top_scan`.
use std::sync::Arc;

use dashgo_kiosk::kiosk::calhome::{calendar_home_top, calendar_home_top_scan};
use dashgo_kiosk::kiosk::scene_index::{self, classify, indices, BANNER, SNAPBACK, TODAY, WEEKROW};
use dashgo_kiosk::kiosk::snapback::is_snapback;
use dashgo_kiosk::render::Scene;
use serde_json::{json, Value};

const CAL: &str = "html[0]>body[0]>div#app[0]>section#calwrap[1]>div#calscroll[2]";

/// A small scene whose owners hit every bit: week rows (one of them with today's cell), the
/// TODAY button, the alert banner + tab, and filler.
fn items(today_row: usize, banner: bool, filler: usize) -> Vec<Value> {
    let mut v = Vec::new();
    for r in 0..4 {
        v.push(json!({"owner": format!("{CAL}>div.weekrow#r{r}[{r}]"), "r": [0, 100 + 80 * r, 900, 80], "pos": v.len()}));
        for c in 0..7 {
            let cls = if r == today_row && c == 3 { "daycell.today" } else { "daycell" };
            v.push(json!({"owner": format!("{CAL}>div.weekrow#r{r}[{r}]>div.{cls}[{c}]"), "r": [c * 120, 100 + 80 * r, 120, 80], "pos": v.len()}));
        }
    }
    v.push(json!({"owner": "html[0]>body[0]>div#app[0]>section#calwrap[1]>button.show#snapback[9]", "r": [700, 500, 120, 40], "pos": v.len()}));
    if banner {
        v.push(json!({"owner": "html[0]>body[0]>div.sev-severe.show#alertbar[1]", "r": [0, 0, 1920, 40], "pos": v.len()}));
        v.push(json!({"owner": "html[0]>body[0]>div.sev-severe.show#alerttab[2]>span[0]", "r": [1800, 40, 100, 30], "pos": v.len()}));
    }
    for i in 0..filler {
        v.push(json!({"owner": format!("html[0]>body[0]>aside#sidebar[3]>div.row[{i}]"), "r": [1000, i, 10, 10], "pos": v.len()}));
    }
    v
}

fn scene(v: Vec<Value>) -> Scene { Scene::from_json(&json!({"bodyBg": "rgb(10,10,13)", "items": v})) }

/// The memo against a fresh walk, for every bit and for the home target.
fn agrees(sc: &Scene) {
    let fresh: Vec<u8> = sc.items.iter().map(|it| classify(it)).collect();
    let memo = scene_index::with_flags(sc, |f| f.to_vec());
    assert_eq!(memo, fresh, "memo bits != fresh classification");
    for bit in [SNAPBACK, BANNER, WEEKROW, TODAY] {
        let want: Vec<usize> = fresh.iter().enumerate().filter(|(_, f)| **f & bit != 0).map(|(i, _)| i).collect();
        assert_eq!(indices(sc, bit), want, "bit {bit}");
    }
    let snap: Vec<usize> = sc.items.iter().enumerate().filter(|(_, it)| is_snapback(it)).map(|(i, _)| i).collect();
    assert_eq!(indices(sc, SNAPBACK), snap);
    assert_eq!(calendar_home_top(sc).to_bits(), calendar_home_top_scan(sc).to_bits(), "home top");
}

#[test]
fn every_bit_is_hit_and_the_home_target_matches_the_walk() {
    scene_index::clear();
    let sc = scene(items(2, true, 5));
    let fl = scene_index::with_flags(&sc, |f| f.to_vec());
    for bit in [SNAPBACK, BANNER, WEEKROW, TODAY] {
        assert!(fl.iter().any(|f| f & bit != 0), "fixture never sets bit {bit}");
    }
    assert!(calendar_home_top_scan(&sc) > 0.0, "fixture's home target must be non-trivial");
    agrees(&sc);
}

#[test]
fn in_place_replacement_growth_shrink_reorder_and_alternation() {
    scene_index::clear();
    let a = scene(items(1, false, 30));
    let b = scene(items(3, true, 10));
    let mut cur = scene(items(1, false, 30));
    agrees(&cur);
    // a slot replaced in place by an item of ANOTHER class (the tick's clock swap, worst case)
    for (k, src) in [(0usize, &b), (5, &b), (29, &a), (33, &b)] {
        let i = k % cur.items.len();
        cur.items[i] = Arc::clone(&src.items[k % src.items.len()]);
        agrees(&cur);
    }
    // a surface opening (append) and closing (truncate)
    cur.items.extend(b.items.iter().cloned());
    agrees(&cur);
    let n = a.items.len();
    cur.items.truncate(n / 2);
    agrees(&cur);
    // a reorder of the same Arcs
    cur.items.reverse();
    agrees(&cur);
    // two scenes asked alternately, frame after frame (base + composed), plus a third
    for _ in 0..4 {
        agrees(&a);
        agrees(&cur);
        agrees(&b);
    }
}

#[test]
fn a_dropped_scene_never_lends_its_answers_to_a_new_one() {
    scene_index::clear();
    // Allocate, ask, drop — many times, alternating classes at the same sizes: if an address were
    // re-used while the memo still matched it, a stale answer would surface here.
    for round in 0..200 {
        let sc = scene(items(round % 4, round % 2 == 0, round % 7));
        agrees(&sc);
        drop(sc);
    }
}
