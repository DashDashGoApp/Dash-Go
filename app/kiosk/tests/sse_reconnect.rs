//! Gate T6 — "SSE reconnect smoke" (audit §5, row C7).
//!
//! Runs the REAL HTTP/SSE client ([`HttpEndpoint`] → `data::http::get_stream`) against a
//! throwaway loopback stub server, with an injected fake clock, so the pinned reconnect policy
//! is exercised end-to-end in a few hundred milliseconds of real time and **no real sleeps of
//! a second or more**:
//!
//! (a) the reconnect delays follow 1/2/4/8 s and reset to 1 s once the greeting frame arrives;
//! (b) a burst of `todo` frames costs exactly ONE dock refetch, and only after 140 ms;
//! (c) a server that refuses connections cannot cause a storm (bounded attempts over 2 min);
//! (d) no reconnect while suspended, one immediately on resume;
//! (e) malformed frames / partial lines / CRLF / comments never kill the loop;
//! (f) the frame parser follows the SSE spec (multi-line data, comments, no trailing blank).
//!
//! Mutations this test is designed to catch: removing `Backoff::reset` on the greeting (a)
//! shows 16 s where 1 s is required; removing the debounce (b) shows 3 refetches, not 1.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use dashgo_kiosk::data::sse::{Parser, BACKOFF_LADDER_MS};
use dashgo_kiosk::kiosk::listsync::{Clock, Control, Driver, HttpEndpoint, Nap};

// ------------------------------------------------------------------ stub server

#[derive(Default)]
struct Ctr {
    accepts: AtomicUsize,
    docks: AtomicUsize,
}

impl Ctr {
    fn accepts(&self) -> usize {
        self.accepts.load(Ordering::SeqCst)
    }
    fn docks(&self) -> usize {
        self.docks.load(Ordering::SeqCst)
    }
}

/// Accept on a loopback port and run `h(conn_index, socket, counters)` per connection (on its
/// own thread, so an open SSE stream never blocks a concurrent dock GET).
fn server<F>(h: F) -> (u16, Arc<Ctr>)
where
    F: Fn(usize, TcpStream, &Arc<Ctr>) + Send + Sync + 'static,
{
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let ctr = Arc::new(Ctr::default());
    let c = ctr.clone();
    let h = Arc::new(h);
    thread::spawn(move || {
        for (i, conn) in l.incoming().enumerate() {
            let Ok(s) = conn else { break };
            c.accepts.fetch_add(1, Ordering::SeqCst);
            let (c2, h2) = (c.clone(), h.clone());
            let _ = thread::Builder::new().spawn(move || h2(i, s, &c2));
        }
    });
    (port, ctr)
}

fn read_req(s: &mut TcpStream) -> String {
    let mut buf = [0u8; 1024];
    let mut v: Vec<u8> = Vec::new();
    while !v.windows(4).any(|w| w == b"\r\n\r\n") && v.len() < 8192 {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => v.extend_from_slice(&buf[..n]),
        }
    }
    String::from_utf8_lossy(&v).into_owned()
}

/// The exact framing the Go handler produces: chunked, no Content-Length, no-store.
fn sse_head(s: &mut TcpStream) {
    let _ = s.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nTransfer-Encoding: chunked\r\n\r\n",
    );
    let _ = s.flush();
}

fn chunk(s: &mut TcpStream, b: &[u8]) {
    let _ = write!(s, "{:x}\r\n", b.len());
    let _ = s.write_all(b);
    let _ = s.write_all(b"\r\n");
    let _ = s.flush();
}

fn serve_dock(s: &mut TcpStream, ctr: &Arc<Ctr>) {
    ctr.docks.fetch_add(1, Ordering::SeqCst);
    let body = br#"{"count":3,"items":[]}"#;
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(body);
    let _ = s.flush();
}

// ------------------------------------------------------------------ seams

struct FakeClock {
    now: Arc<AtomicU64>,
    log: Vec<(u64, Nap)>,
}

impl FakeClock {
    fn new(now: Arc<AtomicU64>) -> Self {
        Self { now, log: Vec::new() }
    }
    fn backoff_sleeps(&self) -> Vec<u64> {
        self.log.iter().filter(|(_, n)| *n == Nap::Backoff).map(|(ms, _)| *ms).collect()
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
    fn sleep(&mut self, ms: u64, nap: Nap) {
        self.log.push((ms, nap));
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

struct Ctl {
    now: Arc<AtomicU64>,
    ctr: Option<Arc<Ctr>>,
    /// Stop once this many connections were accepted.
    stop_at_accepts: Option<usize>,
    /// Stop once at least this many dock GETs were served.
    stop_at_docks: Option<usize>,
    /// Stop once the fake clock passes this.
    stop_at_ms: Option<u64>,
    /// `[from, to)` fake-clock window in which the kiosk is "hidden".
    suspend: Option<(u64, u64)>,
}

impl Ctl {
    fn new(now: Arc<AtomicU64>) -> Self {
        Self { now, ctr: None, stop_at_accepts: None, stop_at_docks: None, stop_at_ms: None, suspend: None }
    }
}

impl Control for Ctl {
    fn suspended(&self) -> bool {
        let now = self.now.load(Ordering::SeqCst);
        matches!(self.suspend, Some((a, b)) if now >= a && now < b)
    }
    fn stop(&self) -> bool {
        let now = self.now.load(Ordering::SeqCst);
        if self.stop_at_ms.is_some_and(|t| now >= t) {
            return true;
        }
        if let Some(c) = &self.ctr {
            if self.stop_at_docks.is_some_and(|n| c.docks() >= n) || self.stop_at_accepts.is_some_and(|n| c.accepts() >= n) {
                return true;
            }
        }
        false
    }
}

fn run(port: u16, clk: &mut FakeClock, ctl: &mut Ctl) -> Driver {
    let mut drv = Driver::new(7);
    let mut got = 0usize;
    let mut out = |_d| got += 1;
    drv.run(&mut HttpEndpoint::new(port), clk, ctl, &mut out);
    assert!(got <= 64, "absurd result count {got}");
    drv
}

fn within(v: u64, base: u64) -> bool {
    v >= base * 80 / 100 && v <= base * 120 / 100
}

// ------------------------------------------------------------------ (a) ladder

#[test]
fn reconnect_ladder_then_reset_on_greeting() {
    // Connections 0..3 close with no response at all (a half-dead server); connection 4 sends
    // the greeting and then closes.
    let (port, ctr) = server(|i, mut s, c| {
        let req = read_req(&mut s);
        assert!(req.starts_with("GET /api/todo/stream "), "{req}");
        if i == 4 {
            sse_head(&mut s);
            chunk(&mut s, b"event: sync.state\ndata: {}\n\n");
        }
        drop(s);
        let _ = c;
    });
    let now = Arc::new(AtomicU64::new(0));
    let mut clk = FakeClock::new(now.clone());
    let mut ctl = Ctl::new(now.clone());
    ctl.ctr = Some(ctr.clone());
    ctl.stop_at_accepts = Some(6);
    ctl.stop_at_ms = Some(120_000);

    let drv = run(port, &mut clk, &mut ctl);
    let sleeps = clk.backoff_sleeps();
    assert!(sleeps.len() >= 5, "too few reconnect waits: {sleeps:?}");
    for (i, base) in BACKOFF_LADDER_MS.iter().take(4).enumerate() {
        assert!(within(sleeps[i], *base), "ladder step {i}: got {} want ~{base}", sleeps[i]);
    }
    // The greeting on connect #5 proves the server healthy: the ladder starts over at 1 s.
    assert!(within(sleeps[4], BACKOFF_LADDER_MS[0]), "no reset after greeting: got {}", sleeps[4]);
    assert!(drv.attempts <= 8, "runaway attempts: {}", drv.attempts);
}

// ------------------------------------------------------------------ (b) debounce

#[test]
fn one_dock_refetch_per_burst_after_140ms() {
    let (port, ctr) = server(|_i, mut s, c| {
        let req = read_req(&mut s);
        if req.starts_with("GET /api/todo/dock ") {
            serve_dock(&mut s, c);
            return;
        }
        assert!(req.starts_with("GET /api/todo/stream "), "{req}");
        sse_head(&mut s);
        chunk(&mut s, b"event: sync.state\ndata: {}\n\n");
        // Separate reads (60 ms apart) so a "fetch per event" bug is visible as 3 GETs; the
        // 140 ms coalescing window must still fold them into one.
        for n in 1..=3 {
            thread::sleep(Duration::from_millis(60));
            let f = format!("event: todo\ndata: {{\"a\":{n}}}\n\n");
            chunk(&mut s, f.as_bytes());
        }
        thread::sleep(Duration::from_millis(500)); // keep the stream open while the refetch runs
        drop(s);
    });
    let now = Arc::new(AtomicU64::new(0));
    let mut clk = FakeClock::new(now.clone());
    let mut ctl = Ctl::new(now.clone());
    ctl.ctr = Some(ctr.clone());
    // Let the whole burst (and a few polls past it) elapse: a per-event fetch shows up as 3 GETs.
    ctl.stop_at_ms = Some(600);

    let drv = run(port, &mut clk, &mut ctl);
    assert_eq!(ctr.docks(), 1, "a 3-frame burst must cost exactly one dock GET");
    assert_eq!(drv.refetches, 1);
    assert_eq!(drv.events, 4, "greeting + 3 todo frames");
    assert!(drv.last_refetch_ms >= 140, "refetch was not debounced: {}ms", drv.last_refetch_ms);
    assert!(drv.last_refetch_ms <= 340, "refetch was late: {}ms", drv.last_refetch_ms);
}

// ------------------------------------------------------------------ (c) no storm

#[test]
fn refused_server_cannot_cause_a_reconnect_storm() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l); // now the port refuses every connection

    let now = Arc::new(AtomicU64::new(0));
    let mut clk = FakeClock::new(now.clone());
    let mut ctl = Ctl::new(now.clone());
    ctl.stop_at_ms = Some(120_000); // a simulated two-minute outage

    let drv = run(port, &mut clk, &mut ctl);
    assert_eq!(drv.connects, 0);
    assert!(drv.attempts >= 5, "gave up too fast: {}", drv.attempts);
    assert!(drv.attempts <= 12, "storm: {} attempts in 2 min", drv.attempts);
    let sleeps = clk.backoff_sleeps();
    assert!(within(*sleeps.last().unwrap(), 30_000), "cap not reached: {sleeps:?}");
}

// ------------------------------------------------------------------ (d) suspend/resume

#[test]
fn no_reconnect_while_suspended_one_on_resume() {
    let (_port, ctr) = server(|_i, mut s, c| {
        let req = read_req(&mut s);
        if req.starts_with("GET /api/todo/dock ") {
            serve_dock(&mut s, c);
            return;
        }
        sse_head(&mut s);
        chunk(&mut s, b"event: sync.state\ndata: {}\n\n");
        thread::sleep(Duration::from_millis(2_000)); // stay open; the client decides to leave
        drop(s);
        let _ = c;
    });
    let port = _port;
    let now = Arc::new(AtomicU64::new(0));
    let mut clk = FakeClock::new(now.clone());
    let mut ctl = Ctl::new(now.clone());
    ctl.ctr = Some(ctr.clone());
    ctl.suspend = Some((300, 800));
    ctl.stop_at_ms = Some(1_200);

    let drv = run(port, &mut clk, &mut ctl);
    assert_eq!(drv.attempt_log.len(), 2, "attempts at {:?} (suspended window 300..800)", drv.attempt_log);
    assert_eq!(drv.attempt_log[0], 0);
    assert!((800..=900).contains(&drv.attempt_log[1]), "resume was not immediate: {:?}", drv.attempt_log);
    assert!(!clk.backoff_sleeps().iter().any(|ms| *ms > 5_000), "a suspend consumed the ladder");
}

// ------------------------------------------------------------------ (e) junk frames

#[test]
fn malformed_frames_partial_lines_and_crlf_never_kill_the_loop() {
    let (port, ctr) = server(|i, mut s, c| {
        let req = read_req(&mut s);
        if req.starts_with("GET /api/todo/dock ") {
            serve_dock(&mut s, c);
            return;
        }
        sse_head(&mut s);
        if i == 0 {
            chunk(&mut s, b"event: sync.state\ndata: {}\r\n\r\n"); // CRLF endings
            chunk(&mut s, b"event: tod"); // ... split mid-field ...
            chunk(&mut s, b"o\r\ndata: {\"x\":1}\r\n"); // ... and NO trailing blank line yet
            chunk(&mut s, b"\r\n: ping\r\n\r\n"); // then it completes; a comment follows
            chunk(&mut s, b"\xff\xfe not utf8\n\n"); // garbage line
            chunk(&mut s, b"retry: 5\nid: 9\n\n"); // fields the pinned policy ignores
            chunk(&mut s, b"event: todo\ndata: {\"x\":2}\n\n");
        } else {
            chunk(&mut s, b"event: sync.state\ndata: {}\n\n");
        }
        thread::sleep(Duration::from_millis(400));
        drop(s);
    });
    let now = Arc::new(AtomicU64::new(0));
    let mut clk = FakeClock::new(now.clone());
    let mut ctl = Ctl::new(now.clone());
    ctl.ctr = Some(ctr.clone());
    ctl.stop_at_docks = Some(1);
    ctl.stop_at_ms = Some(3_000);

    let drv = run(port, &mut clk, &mut ctl);
    assert_eq!(ctr.docks(), 1, "the recovered frames did not produce their one refetch");
    assert!(drv.events >= 2, "events lost to the junk: {}", drv.events);
    assert_eq!(drv.connects, 1, "junk must not force a reconnect: {:?}", drv.attempt_log);
}

// ------------------------------------------------------------------ (f) parser spec

#[test]
fn parser_multi_line_data_comments_and_no_trailing_blank_line() {
    let mut p = Parser::new();
    p.push(b": ping\n\nevent: todo\ndata: one\ndata: two\n\n");
    let f = p.poll().expect("one frame");
    assert_eq!(f.event, "todo");
    assert_eq!(f.data, "one\ntwo");
    assert!(p.poll().is_none());

    // No trailing blank line: nothing is dispatched, and a later push completes it.
    let mut p = Parser::new();
    p.push(b"event: todo\ndata: {\"a\":1}\n");
    assert!(p.poll().is_none());
    p.push(b"\n");
    assert_eq!(p.poll().unwrap().data, "{\"a\":1}");

    // CRLF and a comment-only keep-alive produce no event.
    let mut p = Parser::new();
    p.push(b": ping\r\n\r\nevent: sync.state\r\ndata: {}\r\n\r\n");
    let f = p.poll().expect("greeting");
    assert!(f.is_greeting());
    assert!(p.poll().is_none());
}
