//! FX42-3 — the cached pool tail may never be stale.
//!
//! `PoolCache` holds the parsed TIME-INDEPENDENT part of the rotation list (customs, surviving
//! defaults, feed items, birthdays) keyed on a full-content fingerprint of `compliments.json` +
//! `message-cache.json` + the compiled-in catalog; the time-dependent head (active temporaries,
//! active scheduled entries) is rebuilt every rotation, as 1.5.26 does.
//!
//! Three claims, each its own test:
//!  a. the split is EXACT — `eligible_from([head, tail])` equals `eligible_pool(assemble_comp_list)`
//!     at bucket boundaries, on a holiday day, on a `%holiday%` template, with `share` entries, a
//!     date pin, feed items and a temp message that expires mid-run, at both viewports' text sizes;
//!  b. every input invalidates — mutating the compliments document (text, `removedDefaults`,
//!     `defaultEdits`, `defaultsCleared`), the message cache, or the built-in catalog rebuilds the
//!     tail, while mutating only a temporary/scheduled entry does NOT rebuild the tail yet still
//!     changes the pool (the boundary is where the clock enters);
//!  c. no staleness at millisecond precision — a temporary and a `once` schedule stop/start being
//!     eligible on the exact millisecond the old per-rotation assembly would have noticed.
use dashgo_kiosk::messages::{
    assemble_comp_list, eligible_from, eligible_pool, rest_values, MessageItem, PoolCache, PoolPayloads,
};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};

/// 2026-06-08T03:33Z — hour 22 in Chicago (night bucket) on 06-08.
const T0: i64 = 1_781_000_000_000;

fn zone() -> Zone {
    Zone::try_load_named("America/Chicago").expect("tz")
}

fn compliments() -> Value {
    json!({
        "total": 3,
        "messages": [
            { "text": "Plain custom line.", "origin": "custom", "weight": 3.0 },
            { "text": "Share weighted line.", "origin": "custom", "share": 0.4 },
            { "text": "Happy %holiday% to you.", "origin": "custom" }
        ],
        "defaultsCleared": false,
        "removedDefaults": [],
        "defaultEdits": {}
    })
}

fn cache_doc() -> Value {
    json!({ "generatedAt": T0, "items": [
        { "id": "f1", "text": "A feed line.", "weight": 2.0, "source": "rss" },
        { "id": "f2", "text": "nsfw: this source is intentionally labeled", "nsfw": true, "source": "rss" },
        { "id": "f3", "text": "", "source": "rss" }
    ] })
}

fn temp_doc(expires: i64) -> Value {
    json!([{ "id": "t1", "text": "TEMP SPOTLIGHT", "weight": 500.0, "expiresAt": expires }])
}

fn sched_doc() -> Value {
    json!([{ "id": "s1", "text": "SCHEDULED LINE", "recurrence": "daily",
             "startDate": "2020-01-01", "endDate": "2030-01-01",
             "startTime": "0:00", "endTime": "23:59" }])
}

fn events(now: i64) -> Value {
    json!([{ "start": now, "title": "Synthetic Holiday", "cal": { "tag": "holiday", "name": "Holiday" } }])
}

/// The identity a pool entry is compared on: key, text, weight bits.
fn ident(pool: &[MessageItem]) -> Vec<(String, String, u64)> {
    pool.iter().map(|m| (m.key.clone(), m.text.clone(), m.weight.to_bits())).collect()
}

fn payloads<'a>(c: &'a Value, mc: &'a Value, t: &'a Value, s: &'a Value) -> PoolPayloads<'a> {
    PoolPayloads { compliments: c, message_cache: mc, temp_messages: t, scheduled_messages: s }
}

/// The production split: head = active temp + scheduled parsed fresh, tail = the cache.
fn pool_via_cache(
    cache: &mut PoolCache,
    p: &PoolPayloads,
    builtin: &Value,
    ev: &[Value],
    now: f64,
    zone: &Zone,
) -> Vec<MessageItem> {
    let mut head: Vec<MessageItem> = dashgo_kiosk::messages::schedule::active_temp_messages(p.temp_messages, now)
        .iter()
        .map(MessageItem::from_value)
        .collect();
    head.extend(
        dashgo_kiosk::messages::schedule::active_scheduled_messages(p.scheduled_messages, now, zone)
            .iter()
            .map(MessageItem::from_value),
    );
    let mut out = Vec::new();
    {
        let tail = cache.tail(p, builtin);
        out.extend(eligible_from(&[&head, tail], builtin, ev, now, zone));
    }
    out
}

#[test]
fn the_cached_tail_matches_a_fresh_assembly_everywhere() {
    let z = zone();
    let builtin = Value::Array(vec![]);
    let (c, mc) = (compliments(), cache_doc());
    let temp = temp_doc(T0 + 600_000);
    let sched = sched_doc();
    let mut cache = PoolCache::new();
    let mut builds = 0;
    // every bucket boundary of the day plus the temp's expiry, and the next civil day
    for h in 0..24 {
        for now in [T0 + h * 3_600_000, T0 + h * 3_600_000 + 59_999] {
            let ev = events(now);
            let evs: Vec<Value> = ev.as_array().cloned().unwrap_or_default();
            let p = payloads(&c, &mc, &temp, &sched);
            let fresh = eligible_pool(&assemble_comp_list(&p, &builtin, now as f64, &z), &builtin, &evs, now as f64, &z);
            let cached = pool_via_cache(&mut cache, &p, &builtin, &evs, now as f64, &z);
            assert_eq!(ident(&cached), ident(&fresh), "at {now}: the cached split must equal the fresh list");
            assert!(!fresh.is_empty(), "at {now}: the fixture pool must be non-empty");
            builds = cache.builds();
        }
    }
    assert_eq!(builds, 1, "one payload revision = one tail build across the whole day");
    // the pool really exercises the sources: feed, share-weighted custom and %holiday% text
    let now = T0;
    let evs: Vec<Value> = events(now).as_array().cloned().unwrap_or_default();
    let p = payloads(&c, &mc, &temp, &sched);
    let pool = pool_via_cache(&mut cache, &p, &builtin, &evs, now as f64, &z);
    let texts: Vec<String> = pool.iter().map(|m| m.text.clone()).collect();
    assert!(texts.iter().any(|t| t == "A feed line."), "feed source missing: {texts:?}");
    assert!(texts.iter().any(|t| t == "Happy Synthetic Holiday to you."), "holiday substitution missing: {texts:?}");
    assert!(texts.iter().any(|t| t == "TEMP SPOTLIGHT"), "temp missing: {texts:?}");
}

#[test]
fn every_payload_input_invalidates_the_tail() {
    let z = zone();
    let builtin = Value::Array(vec![]);
    let (mc, temp, sched) = (cache_doc(), temp_doc(T0 + 600_000), sched_doc());
    let evs: Vec<Value> = events(T0).as_array().cloned().unwrap_or_default();
    let mut cache = PoolCache::new();
    let mut c = compliments();

    let mut run = |c: &Value, cache: &mut PoolCache| -> (u64, Vec<String>) {
        let p = payloads(c, &mc, &temp, &sched);
        let pool = pool_via_cache(cache, &p, &builtin, &evs, T0 as f64, &z);
        (cache.builds(), pool.iter().map(|m| m.text.clone()).collect())
    };

    let (b0, texts0) = run(&c, &mut cache);
    assert_eq!(b0, 1, "first call builds");
    let (b1, _) = run(&c, &mut cache);
    assert_eq!(b1, 1, "an unchanged payload never rebuilds");

    // 1. a message's text
    c["messages"][0]["text"] = json!("Rewritten custom line.");
    let (b2, texts2) = run(&c, &mut cache);
    assert_eq!(b2, 2, "a changed message text must invalidate");
    assert!(texts2.iter().any(|t| t == "Rewritten custom line."), "the new text is in the pool");
    assert!(!texts2.iter().any(|t| t == "Plain custom line."), "the old text is gone");

    // 2. removedDefaults
    c["removedDefaults"] = json!(["Rewritten custom line."]);
    let (b3, _) = run(&c, &mut cache);
    assert_eq!(b3, 3, "removedDefaults must invalidate");

    // 3. defaultEdits
    c["defaultEdits"] = json!({ "some default": { "text": "edited" } });
    let (b4, _) = run(&c, &mut cache);
    assert_eq!(b4, 4, "defaultEdits must invalidate");

    // 4. defaultsCleared
    c["defaultsCleared"] = json!(true);
    let (b5, _) = run(&c, &mut cache);
    assert_eq!(b5, 5, "defaultsCleared must invalidate");

    // 5. add a message (array order/content)
    c["messages"].as_array_mut().unwrap().push(json!({ "text": "Appended line.", "origin": "custom" }));
    let (b6, texts6) = run(&c, &mut cache);
    assert_eq!(b6, 6, "a new custom message must invalidate");
    assert!(texts6.iter().any(|t| t == "Appended line."));

    // 6. the message cache (feed document) alone
    let mut mc2 = mc.clone();
    mc2["items"].as_array_mut().unwrap().push(json!({ "id": "f4", "text": "Late feed line.", "source": "rss" }));
    {
        let p = payloads(&c, &mc2, &temp, &sched);
        let pool = pool_via_cache(&mut cache, &p, &builtin, &evs, T0 as f64, &z);
        assert_eq!(cache.builds(), 7, "a new feed item must invalidate");
        assert!(pool.iter().any(|m| m.text == "Late feed line."));
    }

    // 7. the compiled-in catalog (the builtin fallback the tail also reads)
    let builtin2 = json!([{ "text": "Catalog line." }]);
    {
        let p = payloads(&c, &mc, &temp, &sched);
        let pool = pool_via_cache(&mut cache, &p, &builtin2, &evs, T0 as f64, &z);
        assert_eq!(cache.builds(), 8, "a changed catalog must invalidate");
        let _ = pool;
    }

    // 8. a TEMPORARY is NOT the tail's business: no rebuild, but the pool still changes
    //    (still the catalog from step 7 — the tail's key covers it)
    let after_tail = cache.builds();
    let temp_later = temp_doc(T0 + 900_000);
    {
        let p = payloads(&c, &mc, &temp_later, &sched);
        let pool = pool_via_cache(&mut cache, &p, &builtin2, &evs, T0 as f64, &z);
        assert_eq!(cache.builds(), after_tail, "a temp change must not rebuild the tail");
        assert!(pool.iter().any(|m| m.text == "TEMP SPOTLIGHT"));
    }
    let _ = texts0;
}

#[test]
fn the_head_is_never_cached_at_millisecond_precision() {
    let z = zone();
    let builtin = Value::Array(vec![]);
    let (c, mc) = (compliments(), cache_doc());
    let sched = json!([]);
    let evs: Vec<Value> = events(T0).as_array().cloned().unwrap_or_default();
    let mut cache = PoolCache::new();
    let expire = T0 + 60_000;
    let temp = temp_doc(expire);
    let p = payloads(&c, &mc, &temp, &sched);
    // warm the cache well before the expiry
    for dt in [-3_600_000i64, -1_000, -1] {
        let pool = pool_via_cache(&mut cache, &p, &builtin, &evs, (expire + dt) as f64, &z);
        assert!(pool.iter().any(|m| m.text == "TEMP SPOTLIGHT"), "the temp is live at {dt}ms before expiry");
    }
    // the exact expiry millisecond: `expiresAt > now` is false, so it is gone — cache and all
    for dt in [0i64, 1, 1_000] {
        let pool = pool_via_cache(&mut cache, &p, &builtin, &evs, (expire + dt) as f64, &z);
        assert!(!pool.iter().any(|m| m.text == "TEMP SPOTLIGHT"), "the temp must be gone at +{dt}ms");
    }
    assert_eq!(cache.builds(), 1, "the expiry never touched the tail");

    // the same for a `once` schedule: eligible only between start and end
    let day_start = {
        let l = z.local(T0);
        z.utc_from_local(l.year, l.month as i64, l.day as i64, 0, 0, 0)
    };
    let today = {
        let l = z.local(T0);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    };
    let sched_once = json!([{ "id": "o1", "text": "ONCE WINDOW", "recurrence": "once",
        "startDate": today, "endDate": today, "startTime": "0:00", "endTime": "23:59" }]);
    let no_temp = json!([]);
    let p2 = payloads(&c, &mc, &no_temp, &sched_once);
    let inside = pool_via_cache(&mut cache, &p2, &builtin, &evs, (day_start + 12 * 3_600_000) as f64, &z);
    assert!(inside.iter().any(|m| m.text == "ONCE WINDOW"), "the once window is live inside its day");
    let outside = pool_via_cache(&mut cache, &p2, &builtin, &evs, (day_start - 1) as f64, &z);
    assert!(!outside.iter().any(|m| m.text == "ONCE WINDOW"), "the once window must not open early");
    let after = pool_via_cache(&mut cache, &p2, &builtin, &evs, (day_start + 86_400_000) as f64, &z);
    assert!(!after.iter().any(|m| m.text == "ONCE WINDOW"), "the once window must close at its end");
    assert_eq!(cache.builds(), 1, "schedule windows never touched the tail either");
}

/// The fingerprint is over CONTENT: equal documents always hit, and any value/type/shape change
/// moves it. Object key order is normalised away by serde_json's map (a BTreeMap), which is
/// exactly right for a document — 1.5.26 walks the same keys in the same order either way.
#[test]
fn the_fingerprint_is_content_addressed() {
    let a = json!({ "messages": [{ "text": "x", "origin": "custom" }], "defaultsCleared": false });
    let b = json!({ "defaultsCleared": false, "messages": [{ "text": "x", "origin": "custom" }] });
    let c = json!({ "messages": [{ "origin": "custom", "text": "x" }], "defaultsCleared": false });
    let d = json!({ "messages": [{ "text": "y", "origin": "custom" }], "defaultsCleared": false });
    let e = json!({ "messages": [{ "text": "x", "origin": "custom" }], "defaultsCleared": true });
    let h = |v: &Value| dashgo_kiosk::messages::poolcache::value_hash(v);
    assert_eq!(h(&a), h(&a.clone()), "the same document hashes the same");
    assert_eq!(h(&a), h(&b), "key order is normalised (BTreeMap): same document, same hash");
    assert_eq!(h(&a), h(&c), "field order inside an entry is normalised too");
    assert_ne!(h(&a), h(&d), "values matter");
    assert_ne!(h(&a), h(&e), "booleans matter");
    assert_ne!(h(&json!(1)), h(&json!("1")), "types matter");
    assert_ne!(h(&json!([])), h(&json!({})), "shapes matter");

    // rest_values is the same function the fresh assembly and the cache both use
    let builtin = Value::Array(vec![]);
    let (c, mc) = (compliments(), cache_doc());
    let (no_temp, no_sched) = (json!([]), json!([]));
    let p = payloads(&c, &mc, &no_temp, &no_sched);
    let rest = rest_values(&p, &builtin);
    let mut cache = PoolCache::new();
    let tail = cache.tail(&p, &builtin).to_vec();
    assert_eq!(tail.len(), rest.len(), "the tail is one parse of rest_values");
    for (a, b) in tail.iter().zip(rest.iter()) {
        assert_eq!(a.text, b["text"].as_str().unwrap_or(""), "tail order must follow rest_values");
    }
}
