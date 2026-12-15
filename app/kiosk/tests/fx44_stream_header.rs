//! FX44 gate — `data::http::get_stream`'s HEADER phase has a TOTAL deadline (the FX39 residual).
//!
//! `READ_TIMEOUT` bounds one read; a peer that answers `HTTP/1.1 200 OK` and then dribbles one
//! header byte every few seconds re-armed that budget on every read, so the phase only ended at the
//! 16 KB header cap — hours of a worker thread held on a socket that never sent the blank line. The
//! BODY must keep its old patience: an idle `text/event-stream` is meant to sit for minutes, so the
//! second test proves the body is NOT deadline-bounded (a stream that drips for longer than the
//! header deadline still delivers every event).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dashgo_kiosk::data::http::{self, Polled};

/// Collect the body's events until the peer closes (bounded by `patience`).
fn drain(mut s: http::Stream, patience: Duration) -> String {
    let end = Instant::now() + patience;
    let mut out = String::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < end {
        match s.read_poll(&mut buf) {
            Ok(Polled::Data(n)) => out.push_str(&String::from_utf8_lossy(&buf[..n])),
            Ok(Polled::Closed) => break,
            Ok(Polled::Empty) => {}
            Err(e) => panic!("stream read failed: {e}"),
        }
    }
    out
}

#[test]
fn a_dribbling_header_ends_on_the_deadline_not_on_the_cap() {
    let l = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut c, _)) = l.accept() {
            let mut sink = [0u8; 1024];
            let _ = c.read(&mut sink);
            // The status line — the response HAS started — then one byte every 250 ms, for ever:
            // the blank line that would end the header never comes.
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\n");
            for _ in 0..400 {
                std::thread::sleep(Duration::from_millis(250));
                if c.write_all(b"X").is_err() {
                    return;
                }
            }
        }
    });
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(http::get_stream(port, "/api/todo/stream").map(|_| ()).map_err(|e| e.0));
    });
    match rx.recv_timeout(Duration::from_secs(8)) {
        Ok(Err(msg)) => assert!(
            msg.contains("no stream headers within"),
            "the header phase must end on its own DEADLINE, not on a read error: {msg:?}"
        ),
        Ok(Ok(())) => panic!("a header that never terminates must not be accepted as a stream"),
        Err(_) => panic!("get_stream still blocked after 8 s — the header phase has no total deadline"),
    }
}

#[test]
fn an_idle_body_is_not_deadline_bounded() {
    let l = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut c, _)) = l.accept() {
            let mut sink = [0u8; 1024];
            let _ = c.read(&mut sink);
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n");
            // Five one-second events: the whole body takes ~5 s, i.e. LONGER than the header
            // deadline. A total deadline on the body would cut this off after event 3.
            for i in 0..5 {
                std::thread::sleep(Duration::from_millis(1000));
                let payload = format!("data: {{\"n\":{i}}}\n\n");
                if c.write_all(format!("{:x}\r\n{payload}\r\n", payload.len()).as_bytes()).is_err() {
                    return;
                }
            }
            let _ = c.write_all(b"0\r\n\r\n");
            let _ = c.flush();
            // Hold the socket open so the close is what ends the body, not a timeout.
            std::thread::sleep(Duration::from_millis(300));
        }
    });
    // Connection-capable stub: `get_stream` dials once.
    let s = http::get_stream(port, "/api/todo/stream").expect("headers arrive at once");
    let body = drain(s, Duration::from_secs(10));
    for i in 0..5 {
        assert!(body.contains(&format!("data: {{\"n\":{i}}}")), "event {i} must still arrive: {body:?}");
    }
}
