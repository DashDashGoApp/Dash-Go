// C8b #41 gate: the Lists-dock ticker decision (app/ui/js/lists-dock.js:264-303) replayed
// deep-equal against fixtures/layout/lists_ticker.json, recorded by record_lists_ticker.mjs from
// the real 1.5.26 JS (Node engine; no locale surface). D31: slot *content* is provider-neutral
// here — the Microsoft summary fetch that produces slots in 1.5.26 is Do Not Port.
//
// Non-vacuity (asserted, counts printed): 12-item cutoffs, "Untitled item" fallbacks, the aria
// first-4 slice, the 2-copy invariant, seconds clamp bounds 28/90, the "NaNs" garbage-measure
// path, boundary needed == clientWidth (+/-1) flips, and both stale-stamp transition families.
// Mutation evidence: changing the +48 pad to +40 in src/layout/lists_ticker.rs fails this gate.
use dashgo_kiosk::layout::lists_ticker::{measure_ticker, ticker_items, ticker_render, ticker_text};
use serde_json::{Value, json};

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/lists_ticker.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

#[allow(clippy::needless_range_loop)]
#[test]
fn lists_ticker_replay_and_matrix_is_covered() {
    let fx = load();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len());
    assert!(inputs.len() >= 200, "468 expected, got {}", inputs.len());

    let mut n_content = 0usize;
    let mut n_measure = 0usize;
    let mut cutoff12 = 0usize;
    let mut untitled = 0usize;
    let mut aria4 = 0usize;
    let mut sec28 = 0usize;
    let mut sec90 = 0usize;
    let mut secnan = 0usize;
    let mut boundary_off = 0usize; // needed <= cw with needed within 1 of cw
    let mut stale_kept = 0usize;

    for (k, o) in inputs.iter().zip(output) {
        if k["c"].as_str() == Some("content") {
            n_content += 1;
            let summary = &k["summary"];
            let got = ticker_render(summary);
            assert_eq!(got, *o, "content case {k}");
            // the item list is exposed identically through the standalone port
            assert_eq!(got["items"], o["items"], "items for {k}");
            let items = ticker_items(summary);
            assert!(items.len() <= 12, "cutoff exceeded");
            if items.len() == 12 {
                cutoff12 += 1;
            }
            if o["aria"].as_str().unwrap_or("").contains("Untitled item") {
                untitled += 1;
            }
            if items.len() > 4 && o["aria"].as_str().unwrap().matches("; ").count() == 3 {
                aria4 += 1;
            }
            let copies = o["copies"].as_array().unwrap();
            assert_eq!(copies.len(), 2, "two copies");
            assert_eq!(copies[0], copies[1]);
        } else {
            n_measure += 1;
            let stale = k["stale"].as_bool().unwrap_or(true);
            let got = measure_ticker(
                stale,
                if stale { Some("41s") } else { None },
                &k["visible"],
                k["reduced"].as_bool().unwrap(),
                k["present"].as_bool().unwrap(),
                &k["sw"],
                &k["cw"],
            );
            assert_eq!(got, *o, "measure case {k}");
            if let Some(s) = got["seconds"].as_str() {
                match s {
                    "28s" => sec28 += 1,
                    "90s" => sec90 += 1,
                    "NaNs" => secnan += 1,
                    "41s" => stale_kept += 1,
                    _ => {}
                }
            }
            // boundary flips: needed == clientWidth (+/-1) must change the decision
            if k["cw"].as_f64().is_some() && k["sw"].as_f64().is_some() && k["visible"].as_bool() == Some(true) && k["reduced"].as_bool() == Some(false) && k["present"].as_bool() == Some(true) {
                let needed = k["sw"].as_f64().unwrap().ceil() + 48.0;
                let cw = k["cw"].as_f64().unwrap();
                if (needed - cw).abs() <= 1.0 && needed <= cw {
                    boundary_off += 1;
                    assert_eq!(got["moving"], false, "off at needed<=cw");
                }
            }
        }
    }

    println!(
        "lists_ticker: {n_content} content + {n_measure} measure; cutoff12 {cutoff12}, untitled {untitled}, aria-first4 {aria4}, 28s {sec28}, 90s {sec90}, NaNs {secnan}, boundary-off {boundary_off}, stale-kept {stale_kept}"
    );
    assert!(cutoff12 >= 2, "MAX_ITEMS cutoff must occur");
    assert!(untitled >= 1, "Untitled item fallback must occur");
    assert!(aria4 >= 1, "aria first-4 slice must occur");
    assert!(sec28 >= 1 && sec90 >= 1, "seconds clamp bounds must occur");
    assert!(secnan >= 1, "garbage-measure NaNs path must occur");
    assert!(boundary_off >= 6, "needed==clientWidth boundaries must occur");
    assert!(stale_kept >= 4, "early-return paths must keep the stale stamp");

    // spot-check the truncation is UTF-16 based (surrogate-pair title stays intact at <=96 units)
    assert_eq!(ticker_text(&Value::String("\u{1F392} Packing list".into())), "\u{1F392} Packing list");
    let long = "x".repeat(97);
    assert_eq!(ticker_text(&Value::String(long)).chars().count(), 96);
    assert!(ticker_text(&Value::String("x".repeat(120))).ends_with('…'));
    assert_eq!(ticker_text(&Value::Null), "Untitled item");
    assert_eq!(ticker_text(&json!(["a", "b"])), "a,b");
    assert_eq!(ticker_text(&json!({})), "[object Object]");
    assert_eq!(ticker_text(&json!("  A\t\n B ")), "A B");
    assert_eq!(ticker_text(&json!("\u{00A0}")), "Untitled item"); // nbsp is \s -> collapses to ""
}

/// Q40 (D35): the ticker is fed by the device-local lists. This is the EXACT summary shape the
/// Go server emits for a device-local install (no Microsoft token): todoDashboardDockSummary
/// (app/internal/todo/todo_store.go:162) reading the permanent local lists, served on
/// /api/todo/dock (lists-dock.js:146-150). Proves the native ticker text/decision comes from
/// local-list slots, and keeps working when nothing Microsoft ever touched it.
#[test]
fn local_list_summary_feeds_the_ticker() {
    let summary = json!({
        "enabled": true,
        "slots": [
            {"slot": "todo", "listId": "local-todo", "title": "To Do", "openCount": 1,
             "items": [
                 {"id": "local-1", "title": "Take the recycling out", "status": "notStarted"},
                 {"id": "local-0", "title": "Done old chore", "status": "completed"}
             ]},
            {"slot": "grocery", "listId": "local-grocery", "title": "Grocery", "openCount": 2,
             "items": [
                 {"id": "local-2", "title": "Oat milk", "status": "notStarted"},
                 {"id": "local-3", "title": "Dish soap", "status": "notStarted"}
             ]},
            // summary_slots (lists-dock.js:37-40) drops slots without listId — a local payload
            // can only surface real lists.
            {"slot": "junk", "title": "No list id", "openCount": 9, "items": [{"title": "phantom"}]}
        ],
        "totalOpenCount": 3
    });

    let items = ticker_items(&summary);
    assert_eq!(
        items,
        vec![
            json!({"title": "To Do", "task": "Take the recycling out"}),
            json!({"title": "Grocery", "task": "Oat milk"}),
            json!({"title": "Grocery", "task": "Dish soap"}),
        ],
        "local slots must feed the ticker, completed items filtered, listId-less slot dropped"
    );

    let got = ticker_render(&summary);
    assert_eq!(got["text"], "To Do · Take the recycling out  \u{2022}  Grocery · Oat milk  \u{2022}  Grocery · Dish soap");
    assert_eq!(got["aria"], "Open Lists items: To Do: Take the recycling out; Grocery: Oat milk; Grocery: Dish soap");
    let copies = got["copies"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    assert_eq!(copies[0], copies[1]);

    // Movement decision on the local content: a long single-line copy overflows the dock
    // viewport (needed = 500+48 = 548 > 220) and the seconds clamp floors at 28s.
    let moving = measure_ticker(false, None, &json!(true), false, true, &json!(500.0), &json!(220.0));
    assert_eq!(moving, json!({"moving": true, "seconds": "28s"}));
    let off = measure_ticker(true, Some("41s"), &json!(true), false, true, &json!(500.0), &json!(548.0));
    assert_eq!(off, json!({"moving": false, "seconds": "41s"}));

    // An empty device-local board (both lists archived-empty) renders the fallbacks and stops.
    let empty = ticker_render(&json!({"enabled": true, "slots": [], "totalOpenCount": 0}));
    assert_eq!(empty["text"], "");
    assert_eq!(empty["aria"], "Open Lists items: Open items");
    let stopped = measure_ticker(true, Some("41s"), &json!(true), false, true, &json!(0.0), &json!(400.0));
    assert_eq!(stopped, json!({"moving": false, "seconds": "41s"}));
}
