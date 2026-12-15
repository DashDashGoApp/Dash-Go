// G6a (message picking): the rotate step must be bit-identical to 1.5.26's JS lane.
//   (a) `assemble_comp_list` reproduces the recorded `COMP_LIST` (order, weight, flags),
//   (b) per step: the eligible pool, the last attempt's candidate list + adjusted weight
//       vector, the exact draw stream, the chosen item, the readable-attempt count, the
//       COMP_UNREADABLE size, the whole recent-history window, and the dwell computation
//       (complimentDelayMs + clockSafeComplimentDelay) all match the recording,
//   (c) the final stores serialise byte-for-byte as the JS localStorage documents, and the
//       seed store's normalisation (junk entries dropped, cap at MESSAGE_RECENT_LIMIT) matches,
//   (d) edge cases: empty pool, single item, a pool entirely inside the exact-repeat
//       cooldown, and a pool whose every candidate is unreadable (fallback + None).
// Fixture: fixtures/messages/pick_replay.json, recorded by
// tools/recorder/record_message_pick.mjs from the real app/ui/js lane in node vm with a
// seeded mulberry32 `Math.random` and a fake `Date`; the only stubbed message function is
// the Lite fit verdict (readable iff the display text fits `maxReadableChars` code points),
// which the Rust side mirrors with `CodePointReadable`. Synthetic household data only.
use std::collections::HashMap;
use std::path::PathBuf;

use dashgo_kiosk::messages::{
    CodePointReadable, MessageItem, PickRng, PoolPayloads, RotationState, assemble_comp_list,
    eligible_pool, pick_next,
    pick::{clock_safe_compliment_delay, compliment_delay_ms},
    state::{MESSAGE_EXACT_COOLDOWN, MESSAGE_RECENT_LIMIT},
};
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;

fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value {
    serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap()
}
fn parse(s: &str) -> Value { serde_json::from_str(s).expect("fixture store document must parse") }

fn ident(d: &Value, i: usize) -> (String, String, String) {
    let e = &d["idents"][i];
    (
        e["k"].as_str().unwrap_or("").to_string(),
        e["cat"].as_str().unwrap_or("").to_string(),
        e["kind"].as_str().unwrap_or("").to_string(),
    )
}
/// Exact bit evidence. The recorder stores every float the replay compares bit-for-bit as
/// its IEEE-754 bits in hex (`f2hex`) as well as in decimal: serde_json's default fast float
/// parser is not correctly rounded for every literal (it lands 1 ULP off on some, e.g.
/// `11.100000000000001`), and a replay assertion must not depend on a parser's rounding mode.
fn bits(v: &Value) -> Vec<u64> {
    v.as_array().unwrap().iter()
        .map(|x| u64::from_str_radix(x.as_str().unwrap(), 16).expect("fixture bit string"))
        .collect()
}
fn bit(v: &Value) -> u64 { u64::from_str_radix(v.as_str().unwrap(), 16).expect("fixture bit string") }
fn eq_exact(what: &str, got: &[f64], want: &[u64]) {
    assert_eq!(got.len(), want.len(), "{what}: length {} vs {}", got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g.to_bits(), *w, "{what}[{i}]: got {g:?} bits={:016x} want {w:016x}", g.to_bits());
    }
}

/// A run of the recorded fixture, shared by the replay assertion.
struct Replay<'a> {
    d: &'a Value,
    zone: Zone,
    builtin: Value,
    comp: Vec<Value>,
    events: Vec<Value>,
}

fn replay(d: &Value) -> Replay<'_> {
    let zone = Zone::try_load_named(d["tz"].as_str().unwrap())
        .expect("the fixture timezone must be loadable");
    let builtin = d["builtinCompliments"].clone();
    let p = &d["payloads"];
    let payloads = PoolPayloads {
        compliments: &p["compliments"],
        message_cache: &p["messageCache"],
        temp_messages: &p["tempMessages"],
        scheduled_messages: &p["scheduledMessages"],
    };
    let start = d["startNowMs"].as_f64().unwrap();
    let comp = assemble_comp_list(&payloads, &builtin, start, &zone);
    // (a) the assembled rotation list, in order, as the JS lane assembled it.
    let rec = d["compList"].as_array().unwrap();
    let got_texts: Vec<String> = comp.iter().map(|c| MessageItem::from_value(c).text).collect();
    let want_texts: Vec<String> = rec.iter().map(|c| c["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(got_texts, want_texts, "COMP_LIST entries (text order)");
    assert_eq!(comp.len(), rec.len(), "COMP_LIST length");
    for (i, (got, want)) in comp.iter().zip(rec.iter()).enumerate() {
        let g = MessageItem::from_value(got);
        assert_eq!(g.text, want["text"].as_str().unwrap(), "compList[{i}].text");
        assert_eq!(g.temporary, want["temporary"].as_bool().unwrap(), "compList[{i}].temporary");
        assert_eq!(g.scheduled, want["scheduled"].as_bool().unwrap(), "compList[{i}].scheduled");
        assert_eq!(g.bday, want["bday"].as_bool().unwrap(), "compList[{i}].bday");
        assert_eq!(g.holiday, want["holiday"].as_bool().unwrap(), "compList[{i}].holiday");
        assert_eq!(g.origin, want["origin"].as_str().unwrap(), "compList[{i}].origin");
        assert_eq!(g.source, want["source"].as_str().unwrap(), "compList[{i}].source");
        // A raw list entry may legitimately carry no weight at all: `eligibleMessage` only
        // defaults it (`weight || 1`, messages-core.js:45), so the list must agree on whether
        // the key exists, then on the number when it does.
        let (gw, ww) = (got.get("weight"), want.get("weight"));
        assert_eq!(gw.is_none(), ww.is_none(), "compList[{i}].weight presence");
        if let (Some(g), Some(w)) = (gw, ww) {
            eq_exact(
                &format!("compList[{i}].weight"),
                &[g.as_f64().unwrap_or(f64::NAN)],
                &[bit(&want["wBits"])],
            );
        }
    }
    let events: Vec<Value> = d["events"].as_array().unwrap().clone();
    Replay { d, zone, builtin, comp, events }
}

#[test]
fn replay_matches_the_js_lane_at_every_step() {
    let d = load("messages/pick_replay");
    let r = replay(&d);
    assert_eq!(d["fn"].as_str().unwrap().contains("pickReadableCompliment"), true);
    assert_eq!(MESSAGE_RECENT_LIMIT, d["recentLimit"].as_u64().unwrap() as usize);
    assert_eq!(MESSAGE_EXACT_COOLDOWN, d["exactCooldown"].as_u64().unwrap() as usize);

    // (c, first half) the seed store normalises exactly as `loadMessageRotationHistory` does.
    let mut state = RotationState::load(&parse(d["seedHistoryJson"].as_str().unwrap()), &parse(d["seedPrefsJson"].as_str().unwrap()));
    let seed_norm = parse(d["seedHistoryNormalizedJson"].as_str().unwrap());
    let seed_norm = seed_norm.as_array().unwrap();
    assert_eq!(state.recent().len(), seed_norm.len(), "seed history normalised length");
    for (i, e) in seed_norm.iter().enumerate() {
        let g = &state.recent()[i];
        assert_eq!(g.key, e["key"].as_str().unwrap(), "seed recent[{i}].key");
        assert_eq!(g.category, e["category"].as_str().unwrap(), "seed recent[{i}].category");
        assert_eq!(g.kind, e["kind"].as_str().unwrap(), "seed recent[{i}].kind");
        assert_eq!(g.ts.to_bits(), e["ts"].as_f64().unwrap().to_bits(), "seed recent[{i}].ts");
    }
    assert_eq!(state.to_prefs_json(), d["seedPrefsJson"].as_str().unwrap(), "seed prefs round-trip");

    let mut rng = PickRng::new(d["seed"].as_u64().unwrap() as u32);
    let mut gate = CodePointReadable(d["maxReadableChars"].as_u64().unwrap() as usize);
    let steps = d["steps"].as_array().unwrap();
    assert!(steps.len() >= 300, "the recording must cover >= 300 decisions");
    let seed_len = seed_norm.len() as i64;
    // (key, ts) -> (category, kind) for every pick this run made, straight from the pool
    // objects the picks came out of (which are themselves asserted against the recording).
    let mut picked: HashMap<(String, u64), (String, String)> = HashMap::new();

    for (n, st) in steps.iter().enumerate() {
        let now = st["t"].as_f64().unwrap();
        let pool = eligible_pool(&r.comp, &r.builtin, &r.events, now, &r.zone);
        let want_p = st["p"].as_array().unwrap();
        assert_eq!(pool.len(), want_p.len(), "step {n}: pool length");
        for (i, item) in pool.iter().enumerate() {
            assert_eq!((item.key.clone(), item.category.clone(), item.kind.as_str().to_string()),
                ident(&d, want_p[i].as_u64().unwrap() as usize), "step {n}: pool[{i}] identity");
        }

        eq_exact(
            &format!("step {n}: pool weights"),
            &pool.iter().map(|p| p.weight).collect::<Vec<f64>>(),
            &bits(&st["pwb"]),
        );

        let out = pick_next(&mut state, &pool, now, &mut rng, &mut gate);
        // (b) draws, candidates, weights, choice, attempts, unreadable set.
        eq_exact(&format!("step {n}: draws"), &out.trace.draws, &bits(&st["rb"]));
        let want_c: Vec<String> = st["c"].as_array().unwrap().iter()
            .map(|i| ident(&d, i.as_u64().unwrap() as usize).0).collect();
        assert_eq!(out.trace.candidates, want_c, "step {n}: candidate keys");
        eq_exact(&format!("step {n}: pick weights"), &out.trace.weights, &bits(&st["wb"]));
        assert_eq!(out.trace.chosen_index, st["ci"].as_i64().unwrap(), "step {n}: chosen index");
        assert_eq!(out.trace.draws.len().saturating_sub(1), st["na"].as_u64().unwrap() as usize, "step {n}: extra attempts");
        assert_eq!(state.unreadable.len(), st["ur"].as_u64().unwrap() as usize, "step {n}: COMP_UNREADABLE size");
        let want_key = st["k"].as_str();
        assert_eq!(out.choice.as_ref().map(|c| c.key.clone()), want_key.map(|s| s.to_string()), "step {n}: choice");

        // history window: entries are recorded as the step that pushed them (seed < 0).
        if let Some(ch) = &out.choice {
            picked.insert((ch.key.clone(), now.to_bits()), (ch.category.clone(), ch.kind.as_str().to_string()));
        }
        if st["pfm"].as_bool().unwrap() {
            let cat = out.choice.as_ref().expect("pfm step must have chosen").category.clone();
            state.show_fewer_messages_like(&cat);
        }
        let win = st["win"].as_array().unwrap();
        assert_eq!(state.recent().len(), win.len(), "step {n}: history length");
        for (i, e) in state.recent().iter().enumerate() {
            let idx = win[i].as_i64().unwrap();
            if idx < 0 {
                let s = &seed_norm[(seed_len + idx) as usize];
                assert_eq!(e.key, s["key"].as_str().unwrap(), "step {n}: history[{i}] seed key");
                assert_eq!(e.category, s["category"].as_str().unwrap(), "step {n}: history[{i}] seed category");
                assert_eq!(e.kind, s["kind"].as_str().unwrap(), "step {n}: history[{i}] seed kind");
                assert_eq!(e.ts.to_bits(), s["ts"].as_f64().unwrap().to_bits(), "step {n}: history[{i}] seed ts");
            } else {
                let src = &steps[idx as usize];
                assert_eq!(e.key, src["k"].as_str().unwrap(), "step {n}: history[{i}] key");
                assert_eq!(e.ts.to_bits(), src["t"].as_f64().unwrap().to_bits(), "step {n}: history[{i}] ts");
                let want = picked.get(&(e.key.clone(), e.ts.to_bits())).expect("pick identity recorded this run");
                assert_eq!(&(e.category.clone(), e.kind.clone()), want, "step {n}: history[{i}] category/kind");
            }
        }

        // dwell: complimentDelayMs on the chosen text, then the clock-safe nudge.
        let base = match &out.choice {
            Some(c) => compliment_delay_ms(&c.text),
            None => 5000.0,
        };
        eq_exact(&format!("step {n}: delay base"), &[base], &[bit(&st["baseb"])]);
        let delay = clock_safe_compliment_delay(now, base, true, true);
        eq_exact(&format!("step {n}: clock-safe delay"), &[delay], &[bit(&st["db"])]);
    }

    // (c, second half) the stores the kiosk would persist after the run.
    assert_eq!(state.to_rotation_json(), d["finalHistoryJson"].as_str().unwrap(), "final rotation store");
    assert_eq!(state.to_prefs_json(), d["finalPrefsJson"].as_str().unwrap(), "final prefs store");
    assert_eq!(state.recent().len() <= MESSAGE_RECENT_LIMIT, true, "history cap");
}

// ---- edge cases (no fixture: the shapes the pool port hands the picker are built by hand)

fn zone() -> Zone { Zone::try_load_named("America/Chicago").unwrap() }
fn item(text: &str, origin: &str, weight: f64) -> MessageItem {
    let v = serde_json::json!({ "text": text, "origin": origin, "weight": weight });
    MessageItem::from_value(&v)
}
fn pool_of(texts: &[&str], origin: &str) -> Vec<MessageItem> {
    let comp: Vec<Value> = texts.iter().map(|t| serde_json::json!({ "text": t, "origin": origin, "weight": 1.0 })).collect();
    eligible_pool(&comp, &Value::Array(vec![]), &[], 1772886600000.0, &zone())
}

#[test]
fn empty_pool_keeps_the_current_message_and_draws_nothing() {
    let mut state = RotationState::empty();
    let mut rng = PickRng::new(7);
    state.last_key = Some(String::from("stale"));
    let out = pick_next(&mut state, &[], 1772886600000.0, &mut rng, &mut CodePointReadable(26));
    assert!(out.choice.is_none(), "nothing to pick from must mean keep the current message");
    assert!(out.trace.draws.is_empty(), "an empty pool must not consume a draw");
    assert_eq!(state.last_key, None, "the JS lane nulls `_lastCompItem` when the pool is empty");
    assert!(state.recent().is_empty(), "a null pick must not touch history");
}

#[test]
fn a_single_item_pool_is_picked_every_time_despite_the_cooldown() {
    let pool = pool_of(&["Only line one."], "custom");
    assert_eq!(pool.len(), 1);
    let mut state = RotationState::empty();
    let mut rng = PickRng::new(11);
    for step in 0..30 {
        let out = pick_next(&mut state, &pool, 1772886600000.0 + step as f64 * 1000.0, &mut rng, &mut CodePointReadable(26));
        assert_eq!(out.choice.as_ref().map(|c| c.key.clone()), Some(pool[0].key.clone()), "step {step}");
        assert_eq!(out.trace.draws.len(), 1, "step {step}: exactly one draw per rotate");
        assert_eq!(out.trace.candidates, vec![pool[0].key.clone()], "step {step}: the cooldown must not starve a 1-item pool");
    }
    assert_eq!(state.recent().len(), 30, "every rotate pushes one entry");
    assert_eq!(state.recent().iter().filter(|e| e.key == pool[0].key).count(), 30);
    assert_eq!(state.recent().windows(2).all(|w| w[0].ts < w[1].ts), true, "history is chronological");
}

#[test]
fn a_pool_fully_inside_the_cooldown_still_picks() {
    let pool = pool_of(&["Alpha line one.", "Bravo line two.", "Charlie line three.", "Delta line four.", "Echo line five."], "custom");
    assert_eq!(pool.len(), 5);
    let mut state = RotationState::empty();
    // 24 recent picks covering every key: the cooldown filter would empty the pool, so it
    // must keep everything instead (messages-core.js:214-216).
    for i in 0..MESSAGE_EXACT_COOLDOWN {
        state.record_pick(&pool[i % pool.len()], 1772886600000.0 + i as f64 * 1000.0);
    }
    assert_eq!(state.recent().len(), MESSAGE_EXACT_COOLDOWN);
    let mut rng = PickRng::new(23);
    for step in 0..12 {
        let out = pick_next(&mut state, &pool, 1772900000000.0 + step as f64 * 1000.0, &mut rng, &mut CodePointReadable(26));
        assert!(out.choice.is_some(), "step {step}: a saturated cooldown must still yield a message");
        assert_eq!(out.trace.candidates.len(), pool.len(), "step {step}: every candidate was kept");
    }
}

#[test]
fn unreadable_pools_fall_back_then_give_up() {
    // Three items, all unreadable at this gate: after three drops the fourth attempt finds an
    // empty candidate list (so it must not consume a draw), and the fallback list is empty
    // too, so the step yields nothing and remembers all three drops.
    let mut pool = pool_of(
        &["Much too long a line for the gate.", "Another far too long line here.",
          "Yet another far too long line for it."],
        "custom",
    );
    for p in pool.iter_mut() {
        p.weight = 1000.0;
    }
    let mut state = RotationState::empty();
    let mut rng = PickRng::new(5);
    let out = pick_next(&mut state, &pool, 1772886600000.0, &mut rng, &mut CodePointReadable(9));
    assert!(out.choice.is_none(), "nothing readable must keep the current message");
    assert_eq!(out.trace.draws.len(), 3, "the loop stops once the pool is exhausted (attempts 4 draws nothing)");
    assert_eq!(out.trace.attempts, 4, "the readable loop is four attempts");
    assert_eq!(state.unreadable.len(), 3, "every dropped pick is remembered, like compUnreadableAdd");
    assert!(state.recent().is_empty(), "a dropped pick never reaches history");

    // Four unreadable non-priority items exhaust all four weighted attempts, so the shortest
    // remaining non-priority message is reached through the fallback, not through the draw.
    let mut longs: Vec<Value> = Vec::new();
    for t in ["Way too long a sentence for the gate.", "Also much too long a sentence here.",
              "Third sentence far too long for it.", "Fourth sentence far too long too."] {
        longs.push(serde_json::json!({"text": t, "origin": "custom", "weight": 1000.0}));
    }
    longs.push(serde_json::json!({"text": "Fits.", "origin": "custom", "weight": 0.01}));
    let pool2: Vec<MessageItem> = eligible_pool(&longs, &Value::Array(vec![]), &[], 1772886600000.0, &zone());
    let mut state2 = RotationState::empty();
    let mut rng2 = PickRng::new(9);
    let out2 = pick_next(&mut state2, &pool2, 1772886600000.0, &mut rng2, &mut CodePointReadable(5));
    assert_eq!(out2.choice.as_ref().map(|c| c.text.clone()), Some("Fits.".to_string()), "shortest non-priority fallback");
    assert_eq!(out2.trace.used_fallback, true, "the fallback path must be reported");
    assert_eq!(out2.trace.draws.len(), 4);
    assert_eq!(state2.unreadable.len(), 4, "the four weighted drops are remembered");
    assert_eq!(state2.recent().len(), 1, "the fallback pick is recorded like any other");
    assert_eq!(state2.recent()[0].key, pool2.last().unwrap().key);
    assert_eq!(state2.recent()[0].kind, "custom");
    assert_eq!(state2.recent()[0].ts.to_bits(), 1772886600000f64.to_bits(), "history ts is the injected clock");
    assert_eq!(state2.recent()[0].category, "custom");
}
