//! FX85c: the tile cache and the request budget, as pure arithmetic (the loop test in
//! `tests/fx85c_radar_budget.rs` drives the whole pipeline against a stub server).
//!
//! One `#[test]` per rule, serialised: the cache and the gate are process-wide statics.
use super::*;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    clear();
    reset_budget();
    g
}

/// `radarAllowRequest` (`radar_tile.go:44-66`): 90 in, the 91st is refused — and the refusal names
/// the instant the oldest request leaves the window, never "retry immediately".
#[test]
fn the_window_allows_ninety_then_names_when_a_slot_frees() {
    let _g = serial();
    for i in 0..REQUEST_LIMIT {
        assert!(claim(9, "rainviewer", 1_000 + i as i64).is_ok(), "request {i} fits the window");
    }
    assert_eq!(remaining(9, "rainviewer", 1_089), 0);
    assert_eq!(claim(9, "rainviewer", 1_089), Err(1_000 + WINDOW_MS), "the 91st waits for the oldest");
    // A different provider is a different window (`radarAllowRequest(provider)`).
    assert!(claim(9, "osm", 1_089).is_ok(), "the base-map budget is its own class");
    // The oldest request ages out exactly at `t + 60 s`.
    assert!(claim(9, "rainviewer", 1_000 + WINDOW_MS).is_ok(), "a slot frees when the window rolls");
}

/// A `429` closes the class for a backoff step even when OUR window still has room (somebody else
/// spent the budget): the retry path must not spin on refusals.
#[test]
fn a_refusal_closes_the_class_for_a_backoff_step() {
    let _g = serial();
    let until = refused(9, "rainviewer", 5_000);
    assert!(until >= 5_000 + BACKOFF_STEP_MS, "a first refusal waits at least one backoff step");
    assert!(claim(9, "rainviewer", until - 1).is_err(), "nothing is sent before the backoff ends");
    assert!(claim(9, "rainviewer", until).is_ok(), "the class opens when the backoff ends");
    let again = refused(9, "rainviewer", until + 1);
    assert!(again > until + 1, "a second refusal backs off further, it does not retry at once");
}

/// `writeTile`/`radar_tile.go:212` send `max-age`; the cache honours it and nothing else, so a
/// reopen inside the tile's life costs no request and a stale tile is re-fetched.
#[test]
fn a_tile_lives_exactly_as_long_as_its_max_age() {
    let _g = serial();
    let p = "/api/radar/tile?provider=rainviewer&z=6&x=1&y=2&t=100";
    remember(3, p, b"png-bytes", DEFAULT_TTL_MS, 0);
    assert!(cached(3, p, DEFAULT_TTL_MS - 1).is_some(), "fresh inside max-age");
    assert!(cached(3, p, DEFAULT_TTL_MS).is_none(), "expired at max-age");
}

/// The byte budget is the real cap on a 512 MB device: the least-recently-used body goes first.
#[test]
fn the_cache_evicts_least_recently_used_past_its_byte_budget() {
    let _g = serial();
    let big = vec![7u8; 2 << 20];
    remember(4, "/a?t=1", &big, DEFAULT_TTL_MS, 0);
    remember(4, "/b?t=2", &big, DEFAULT_TTL_MS, 0);
    assert!(cached(4, "/a?t=1", 1).is_some(), "a use makes /a the most recent");
    remember(4, "/c?t=3", &big, DEFAULT_TTL_MS, 0); // 6 MiB asked, 4 MiB allowed
    let (entries, bytes, peak) = stats();
    assert_eq!(entries, 2, "only two bodies fit the byte budget");
    assert!(bytes <= CACHE_MAX_BYTES, "the byte cap holds: {bytes}");
    assert!(peak <= CACHE_MAX_BYTES, "the peak never exceeds the cap: {peak}");
    assert!(cached(4, "/a?t=1", 2).is_some(), "the used body survived");
    assert!(cached(4, "/b?t=2", 2).is_none(), "the least-recently-used body was dropped");
}

/// Frames roll out of the timeline every publish; their tiles must not sit in the cache for ever.
#[test]
fn tiles_of_frames_that_left_the_timeline_are_dropped() {
    let _g = serial();
    remember(5, "/api/radar/tile?provider=rainviewer&z=6&x=1&y=2&t=100", b"old", DEFAULT_TTL_MS, 0);
    remember(5, "/api/radar/tile?provider=rainviewer&z=6&x=1&y=2&t=200", b"new", DEFAULT_TTL_MS, 0);
    remember(5, "/api/map/tile?z=6&x=1&y=2", b"base", DEFAULT_TTL_MS, 0);
    keep_times(&[200]);
    assert!(cached(5, "/api/radar/tile?provider=rainviewer&z=6&x=1&y=2&t=100", 1).is_none(), "a rolled-out frame's tile is gone");
    assert!(cached(5, "/api/radar/tile?provider=rainviewer&z=6&x=1&y=2&t=200", 1).is_some(), "a live frame's tile stays");
    assert!(cached(5, "/api/map/tile?z=6&x=1&y=2", 1).is_some(), "the base map is not a frame");
}

/// The TTL comes from the server's own header, clamped: `no-store` keeps nothing, a lying week is
/// capped at [`MAX_TTL_MS`].
#[test]
fn the_ttl_is_read_from_the_servers_cache_control() {
    let _g = serial();
    let with = |cc: &str| http::Response { status: 200, headers: vec![("cache-control".into(), cc.into())], body: Vec::new() };
    assert_eq!(ttl_from(&with("private, max-age=90")), 90_000);
    assert_eq!(ttl_from(&with("private, max-age=0")), 0);
    assert_eq!(ttl_from(&with("private, no-store")), 0);
    assert_eq!(ttl_from(&with("private, max-age=604800")), MAX_TTL_MS, "a week is capped");
    assert_eq!(ttl_from(&http::Response { status: 200, headers: vec![], body: Vec::new() }), DEFAULT_TTL_MS);
}
