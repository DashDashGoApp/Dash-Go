//! HTTP-client tests for the S1 data client: framing (Content-Length, chunked, chunk
//! extensions, both-headers precedence), garbage rejection, status surfacing, the size cap,
//! and end-to-end `get()` against a throwaway loopback stub server (no ports, no fixtures).
use std::io::{Read, Write};
use std::net::TcpListener;

use dashgo_kiosk::data::http::{get, get_stream, parse_response};
use dashgo_kiosk::data::http_auth::{self, Method};
use dashgo_kiosk::data::family_api;
use dashgo_kiosk::kiosk::msgpin;

fn resp(headers: &str, body: &[u8]) -> Vec<u8> {
    let mut v = format!("HTTP/1.1 200 OK\r\n{headers}\r\n").into_bytes();
    v.extend_from_slice(body);
    v
}

#[test]
fn content_length_framing() {
    let r = parse_response(&resp("Content-Length: 5\r\n", b"helloEXTRA")).unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"hello"); // exactly Content-Length bytes, trailing close-framed slop dropped
}

#[test]
fn chunked_framing_with_extensions_and_case_insensitive_header() {
    let r = parse_response(&resp("Transfer-Encoding: ChuNked\r\n", b"5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\n\r\n")).unwrap();
    assert_eq!(r.body, b"hello world");
}

#[test]
fn chunked_wins_over_content_length() {
    let r = parse_response(&resp("Content-Length: 99\r\nTransfer-Encoding: chunked\r\n", b"2\r\nhi\r\n0\r\n\r\n")).unwrap();
    assert_eq!(r.body, b"hi");
}

#[test]
fn connection_close_no_length_is_body_verbatim() {
    let r = parse_response(&resp("", b"plain")).unwrap();
    assert_eq!(r.body, b"plain");
}

#[test]
fn rejects_garbage_truncated_and_bad_numbers() {
    assert!(parse_response(b"not http at all\r\n\r\nx").is_err()); // no HTTP/1.x status line
    assert!(parse_response(b"HTTP/1.1 XY Z\r\n\r\n").is_err()); // unparseable status code
    assert!(parse_response(&resp("Content-Length: 100\r\n", b"short")).is_err()); // short body
    assert!(parse_response(&resp("Transfer-Encoding: chunked\r\n", b"5\r\nhel")).is_err()); // truncated chunk
    assert!(parse_response(&resp("Transfer-Encoding: chunked\r\n", b"zz\r\nhel\r\n0\r\n\r\n")).is_err()); // bad hex
    assert!(parse_response(b"no terminator").is_err());
}

#[test]
fn status_reaches_the_caller_body_snippet() {
    // get() maps non-200 to an error containing the status and a body snippet (JSON error docs).
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 512];
        let _ = s.read(&mut buf);
        let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 13\r\nConnection: close\r\n\r\n{\"e\":\"nope\"}\n");
    });
    let e = get(port, "/nope", 4096).unwrap_err().to_string();
    assert!(e.contains("404") && e.contains("nope"), "{e}");
}

#[test]
fn get_round_trips_chunked_and_enforces_cap_and_path_guard() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 512];
        let n = s.read(&mut buf).unwrap();
        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
        assert!(req.starts_with("GET /api/x HTTP/1.1\r\n"), "bad request line: {req}");
        assert!(req.contains("Connection: close"), "must not keep-alive: {req}");
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n7\r\nabcdefg\r\n0\r\n\r\n");
    });
    assert_eq!(get(port, "/api/x", 4096).unwrap(), b"abcdefg");

    // Cap: response larger than max_bytes aborts before the body ever lands.
    let l2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port2 = l2.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = l2.accept().unwrap();
        let mut buf = [0u8; 512];
        let _ = s.read(&mut buf);
        let _ = s.write_all(&resp("Content-Length: 100000\r\n", &vec![b'x'; 100000]));
    });
    let e = get(port2, "/big", 1024).unwrap_err().to_string();
    assert!(e.contains("cap"), "{e}");

    // Path guard: request smuggling via spaces/CRLF never reaches the wire.
    // (main-agent review: assert the GUARD rejected it, not a refused connection)
    for bad in ["http://evil/", "/a b", "/a\r\nX: y"] {
        let e = get(port, bad, 4096).unwrap_err().to_string();
        assert!(e.contains("invalid request path"), "{bad:?} -> {e}");
    }
}

// FX39: a chunk SIZE LINE is untrusted input, and `start + n` used to wrap.
//
// With the size line `fffffffffffffffe` the wrapped end (16) lands INSIDE that line, so the
// "chunk ends with CRLF" test is satisfied by the size line's own CRLF and the body slice runs
// `body[18..16]` -> `slice index starts at 18 but ends at 16` on the fetch thread. Now: a checked
// add plus an explicit "n must fit in the bytes left" rejection.
#[test]
fn a_chunk_size_line_that_wraps_is_rejected_not_a_slice_panic() {
    let e = parse_response(&resp("Transfer-Encoding: chunked\r\n", b"fffffffffffffffe\r\n")).err().expect("a wrapping size line must be an error").to_string();
    assert!(e.contains("chunked:") && e.contains("exceeds the 0 bytes left"), "{e}");
    // the same shape with one real byte behind it, so the wrap lands inside the line either way
    let e = parse_response(&resp("Transfer-Encoding: chunked\r\n", b"fffffffffff0\r\nhi\r\n0\r\n\r\n")).err().expect("a wrapping size line must be an error").to_string();
    assert!(e.contains("chunked:"), "{e}");
}

/// The STREAM de-framer: a chunk size near `usize::MAX` must fail the poll, not grow the read
/// buffer until the device gives up (nor wrap into a slice panic).
#[test]
fn a_stream_chunk_size_that_wraps_errors_the_poll() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 512];
        let _ = s.read(&mut buf);
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
        let _ = s.write_all(b"fffffffffffffffe\r\n");
        std::thread::sleep(std::time::Duration::from_millis(50));
    });
    // FX44: the header phase may already hold the size line (one read can carry both), in which
    // case `get_stream` itself rejects it; otherwise it lands a poll or two later. Either way it
    // must be an error naming the cap, never a buffer grown to the bogus size.
    let mut out = [0u8; 256];
    let err: Option<String> = match get_stream(port, "/api/stream") {
        Err(e) => Some(e.to_string()),
        Ok(mut st) => (0..50).find_map(|_| match st.read_poll(&mut out) {
            Err(e) => Some(e.to_string()),
            Ok(_) => { std::thread::sleep(std::time::Duration::from_millis(20)); None }
        }),
    };
    let e = err.expect("a wrapping chunk size must be an error");
    assert!(e.contains("over"), "{e}");
}

// FX39: a peer that DRIBBLES one byte at a time never trips a per-read timeout, so a 5 s read
// budget bought 5 s x every read — an unbounded freeze on the frame thread. A request now carries
// a TOTAL wall-clock deadline (3 s UI-facing), re-armed per read with what is left of it.
fn dribbler(port_holder: TcpListener, head: &'static [u8], bytes: usize) {
    std::thread::spawn(move || {
        let (mut s, _) = port_holder.accept().unwrap();
        let mut buf = [0u8; 512];
        let _ = s.read(&mut buf);
        let _ = s.write_all(head);
        for _ in 0..bytes {
            if s.write_all(b"x").is_err() { return; }
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        // hold the connection open, silent: the per-read budget alone would wait 5 s more
        std::thread::sleep(std::time::Duration::from_secs(10));
    });
}

#[test]
fn a_dribbling_server_is_cut_off_by_the_total_deadline() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    dribbler(l, b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n", 10);
    let t0 = std::time::Instant::now();
    let e = get(port, "/api/slow", 1 << 20).err().expect("a dribbling server must not answer 200").to_string();
    let took = t0.elapsed();
    assert!(e.contains("no complete response within 3000ms"), "{e}");
    assert!(took < std::time::Duration::from_millis(3_900), "the total deadline must cut it off, took {took:?}");
}

#[test]
fn a_dribbling_server_does_not_hold_a_console_write() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    dribbler(l, b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n", 10);
    let t0 = std::time::Instant::now();
    let e = http_auth::send(port, Method::Post, "/api/control/x", Some(b"{}"), &[], 1 << 20).err()
        .expect("a dribbling server must not answer 200").to_string();
    let took = t0.elapsed();
    assert!(e.contains("no complete response within 3000ms"), "{e}");
    assert!(took < std::time::Duration::from_millis(3_900), "the total deadline must cut it off, took {took:?}");
}

// FX39: two loopback clients had NO read timeout at all (`msgpin::post` and `family_api::inbox_load`
// both ended in `read_to_end`), so an accept-and-never-answer server froze the frame thread for
// ever — the one failure class with no upper bound. Both now ride the shared client. The call runs
// on its own thread here so a regression FAILS the gate instead of hanging it.
fn bounded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(f()); });
    rx.recv_timeout(std::time::Duration::from_secs(8)).ok()
}

/// A listener that accepts and then says nothing at all (it is dropped at the end of the test).
fn silent_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 512];
        let _ = s.read(&mut buf);
        std::thread::sleep(std::time::Duration::from_secs(30));
    });
    port
}

#[test]
fn a_silent_server_cannot_freeze_a_message_action() {
    let port = silent_server();
    let r = bounded(move || msgpin::post(port, "/api/messages/act", &serde_json::json!({"a": 1}), None))
        .expect("msgpin::post must return within the read deadline, not block for ever");
    assert!(r.is_err(), "a silent server is a transport error: {r:?}");
}

#[test]
fn a_silent_server_cannot_freeze_a_family_inbox() {
    let port = silent_server();
    let r = bounded(move || family_api::inbox_load(port, "p1", "t")).expect("inbox_load must return within the read deadline");
    assert!(r.is_none(), "a silent server is None, not a hang: {r:?}");
}

#[test]
fn connect_refusal_is_an_error_not_a_panic() {
    // Bind then drop a port that is closed again by the time we dial it.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    assert!(get(port, "/api/x", 4096).is_err());
}
