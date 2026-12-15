//! FX40 — the REQUEST LANE: one blocking loopback request for ONE surface, run on a worker thread
//! so that **no tap, press, release or frame step ever waits for the network**.
//!
//! The kiosk is a single thread (`xhost::run_x` → `frame::run`: `wait_input`, the event seams, the
//! frame step and `present`). Every synchronous `TcpStream` request made from that thread stops
//! input, the clock and the glass for up to `CONNECT_TIMEOUT` 1.5 s / `READ_TIMEOUT` 5 s
//! (`data/http.rs:13-15`), and the launcher's watchdog turns a long enough stall into a `hang`
//! strike. This module is the reusable shape that takes such a call off the frame thread:
//!
//! * [`Lane::submit`] hands a **closure** (`FnOnce() -> R + Send`) to a worker thread and returns
//!   immediately. The closure owns everything it needs (`HttpTodo::new(port)`, owned ids/strings),
//!   so the caller keeps no borrow of the session state while the request is in flight.
//! * ONE in-flight request per **surface key** ([`key`]) — a second `submit` for a key that is
//!   already out is refused (`false`) instead of queueing, which is what 1.5.26's own guards do
//!   (`if(timer)return` `lists-core.js:158`; `if(DASH_LIST_DOCK.pendingTaskKey)return`
//!   `lists-dock.js:246`). A caller that WANTS a queue (a write burst) passes a per-request key.
//! * Answers are tagged with the lane's **generation**. [`Lane::bump`] invalidates every answer
//!   already in flight (the surface closed, the console relocked, the card was re-read), so a late
//!   answer can never be applied to a surface that has moved on. `poll` drops those.
//! * The frame thread picks answers up with a plain `try_recv` — [`Lane::poll`] — once per frame.
//! * The worker also **wakes the loop** the instant an answer lands: it writes one byte into the
//!   self-pipe `xhost::wait_input` already polls (the FX24 event-map wake, [`super::evmap_wake`]),
//!   so the adoption frame is the very next iteration instead of the next clock tick. The lane
//!   keeps working with the wake switched off (`DASHGO_KIOSK_EVMAP_POLL=1`): answers then land on
//!   the loop's own deadlines (≤1 s with seconds shown, ≤5 s behind the beacon) — correctness is
//!   unchanged, only the hand-off latency is.
//!
//! Only `data::http` / `data::http_auth` may be dialled from a job (both are 127.0.0.1-only); the
//! lane itself opens no sockets and knows nothing about the wire.
//!
//! # Converting a site (FX44 follows this list)
//! 1. **Name the surface key.** `req_lane::key("lists-open", port)` — one key per thing that must
//!    not be concurrent. A write burst that must all arrive gets `format!("lists-write:{port}:{n}")`.
//! 2. **Define the reply** as a small `enum`/struct next to the site's state machine (owned data
//!    only, `Send`), so the frame thread decides what an answer MEANS. The worker never touches
//!    session state.
//! 3. **Submit from the seam that used to block**, with the closure holding owned clones:
//!    `if lane.submit(k, move || { let mut h = HttpTodo::new(port); h.patch(&list, &task, Patch::Status(&next)) })`
//!    — paint the optimistic state (and repaint) BEFORE this call, then return.
//! 4. **Poll once per frame** (`poll`), apply the reply in the site's own words, and repaint only
//!    when something moved — the frame step / seam already returns "the picture changed".
//! 5. **`bump()` when the surface it belongs to ends** (close, relock, re-read the card), so a
//!    request that was in flight cannot land on the next one.
//!
//! Kept small on purpose: one worker thread per lane (three in the kiosk: dock, lists, update
//! poll), an mpsc queue in and an mpsc queue out, no locks held across a request.
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

/// A surface key: `"<surface>:<port>"` (or a per-request suffix for a write burst).
pub type Key = String;

/// The loop's backstop sampling cadence while a request is in flight: the wake byte normally lands
/// the answer on the very next iteration, but a host without the self-pipe must still adopt quickly.
pub const POLL_MS: u64 = 50;

/// The key shape every site uses: the surface name plus the control-server port, so two test
/// stubs in one process can never collide on a key.
pub fn key(surface: &str, port: u16) -> Key {
    format!("{surface}:{port}")
}

struct Job<R> {
    key: Key,
    epoch: u64,
    run: Box<dyn FnOnce() -> R + Send>,
}

struct Done<R> {
    key: Key,
    epoch: u64,
    reply: R,
    ms: u64,
}

/// One answer that landed, tagged with the key and the generation it was submitted under.
pub struct Landed<R> {
    pub key: Key,
    pub generation: u64,
    pub reply: R,
    /// Wall time the request took, as the worker measured it (reported, never waited for).
    pub ms: u64,
}

/// What the lane has done so far — the witness a test (and the STATS line) reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Jobs handed to the worker.
    pub sent: u64,
    /// Answers dropped because their surface had moved on (`bump`).
    pub dropped: u64,
    /// Answers delivered to the caller.
    pub landed: u64,
    /// Refused submits (one already in flight for that key).
    pub refused: u64,
}

/// A request lane: a worker thread, a job queue and an answer queue.
pub struct Lane<R: Send + 'static> {
    name: &'static str,
    tx: Sender<Job<R>>,
    rx: Receiver<Done<R>>,
    /// Keys with a request out (one per key).
    inflight: Vec<Key>,
    /// Answers [`Lane::wait_idle`] took off the channel while a TEST waited: handed back, in order,
    /// by the next [`Lane::poll`] so the frame step still adopts them exactly once.
    held: Vec<Landed<R>>,
    epoch: u64,
    stats: Stats,
}

impl<R: Send + 'static> Lane<R> {
    /// Start a lane and its worker thread. A thread that cannot be spawned is not fatal: the lane
    /// then refuses every submit and `poll` never yields, exactly as if the request had failed.
    pub fn new(name: &'static str) -> Lane<R> {
        let (jtx, jrx) = channel::<Job<R>>();
        let (dtx, drx) = channel::<Done<R>>();
        let _ = std::thread::Builder::new().name(format!("req-{name}")).stack_size(256 * 1024).spawn(move || {
            // One job at a time, in submit order. The lane's `Drop` closes `jrx`, which ends this.
            while let Ok(job) = jrx.recv() {
                let t = std::time::Instant::now();
                let reply = (job.run)();
                // A closed answer queue is NOT a reason to skip the jobs still queued behind this
                // one: `ListsApp::drop` flushes its batch into the lane as the surface closes, and
                // those writes must still leave (`lists-actions.js:273` — flush, never await).
                let _ = dtx.send(Done { key: job.key, epoch: job.epoch, reply, ms: t.elapsed().as_millis() as u64 });
                super::evmap_wake::notify();
            }
        });
        Lane { name, tx: jtx, rx: drx, inflight: Vec::new(), held: Vec::new(), epoch: 0, stats: Stats::default() }
    }

    /// The lane's name (it is also the worker thread's name).
    pub fn name(&self) -> &'static str { self.name }

    /// Run `job` on the worker. `false` = a request is already out for `key`, or the worker is
    /// gone; nothing was sent either way.
    pub fn submit<F>(&mut self, key: Key, job: F) -> bool
    where
        F: FnOnce() -> R + Send + 'static,
    {
        if self.inflight.contains(&key) {
            self.stats.refused += 1;
            return false;
        }
        let epoch = self.epoch;
        let sent = self.tx.send(Job { key: key.clone(), epoch, run: Box::new(job) }).is_ok();
        if sent {
            self.inflight.push(key);
            self.stats.sent += 1;
        } else {
            self.stats.refused += 1;
        }
        sent
    }

    /// Is a request out for `key`?
    pub fn busy(&self, key: &str) -> bool { self.inflight.iter().any(|k| k == key) }

    /// How many requests are out, across every key.
    pub fn inflight(&self) -> usize { self.inflight.len() }

    /// The current generation (what a submit is tagged with).
    pub fn generation(&self) -> u64 { self.epoch }

    /// The surface moved on: every answer still in flight becomes STALE (dropped by `poll`) and
    /// every key becomes free again. A stop/close/re-read is exactly this.
    pub fn bump(&mut self) {
        self.epoch += 1;
        self.inflight.clear();
    }

    /// The frame thread's once-per-frame pickup: the next answer that is still wanted, or `None`.
    /// Answers tagged with an older generation are dropped here (never handed out).
    pub fn poll(&mut self) -> Option<Landed<R>> {
        if !self.held.is_empty() {
            return Some(self.held.remove(0));
        }
        self.take()
    }

    /// The channel-only pickup: an answer straight off the worker (never the HELD queue, so a
    /// waiting caller can drain it without handing the same answer to itself twice).
    fn take(&mut self) -> Option<Landed<R>> {
        loop {
            match self.rx.try_recv() {
                Ok(d) => {
                    self.inflight.retain(|k| *k != d.key);
                    if d.epoch != self.epoch {
                        self.stats.dropped += 1;
                        continue;
                    }
                    self.stats.landed += 1;
                    return Some(Landed { key: d.key, generation: d.epoch, reply: d.reply, ms: d.ms });
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    // The worker is gone (it never was, or it panicked): nothing more will land, and
                    // the answers' keys are meaningless now.
                    self.inflight.clear();
                    return None;
                }
            }
        }
    }

    /// Block until an answer lands or `ms` wall milliseconds pass. A TEST / one-shot door only —
    /// the frame thread must use [`Self::poll`] and never wait.
    pub fn wait_for(&mut self, ms: u64) -> Option<Landed<R>> {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        loop {
            if let Some(l) = self.poll() {
                return Some(l);
            }
            if std::time::Instant::now() >= end {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Block until no request is out (or `ms` wall milliseconds pass), taking every answer that
    /// lands into the HELD queue so the next [`Self::poll`] still hands it to the caller. A TEST /
    /// one-shot door: the frame thread uses [`Self::poll`] and never waits.
    pub fn wait_idle(&mut self, ms: u64) -> usize {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        let mut held = 0;
        loop {
            while let Some(l) = self.take() {
                self.held.push(l);
                held += 1;
            }
            if self.inflight.is_empty() || std::time::Instant::now() >= end {
                return held;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// What this lane has done so far.
    pub fn stats(&self) -> Stats { self.stats }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Wait for the next answer (bounded: the workers are threads, the test may not sleep long).
    fn wait<R: Send + 'static>(lane: &mut Lane<R>) -> Option<Landed<R>> {
        for _ in 0..2_000 {
            if let Some(l) = lane.poll() {
                return Some(l);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        None
    }

    /// The injected FAKE transport: no sockets, just a closure with a payload. An answer reaches the
    /// frame thread's own `poll`, tagged with the key it was asked for.
    #[test]
    fn an_answer_lands_on_the_callers_poll() {
        let mut lane: Lane<Result<String, String>> = Lane::new("t-unit");
        assert!(lane.submit(key("fake", 1), || Ok("payload".to_string())));
        let l = wait(&mut lane).expect("the fake transport answered");
        assert_eq!(l.key, "fake:1");
        assert_eq!(l.generation, 0);
        assert_eq!(l.reply.as_deref(), Ok("payload"));
        assert_eq!(lane.stats().sent, 1);
        assert_eq!(lane.stats().refused, 0);
        assert_eq!(lane.inflight(), 0);
    }

    /// ONE in flight per key: the second submit is refused (1.5.26's `if(pendingKey)return`), and
    /// the refusal does not queue the job.
    #[test]
    fn one_request_per_key_at_a_time() {
        let mut lane: Lane<u32> = Lane::new("t-bound");
        let (hold, gate) = channel::<()>();
        let taken = Arc::new(AtomicUsize::new(0));
        let t2 = taken.clone();
        assert!(lane.submit(key("dock", 9), move || {
            let _ = gate.recv(); // blocks the worker until the test releases it
            t2.fetch_add(1, Ordering::SeqCst);
            1
        }));
        assert!(lane.busy("dock:9"));
        assert!(!lane.submit(key("dock", 9), || 2), "a second request for the same key is refused");
        assert!(lane.submit(key("lists", 9), || 3), "a different surface is free");
        assert_eq!(lane.stats().refused, 1);
        // Release the first job; both answers come back, in submit order.
        let _ = hold.send(());
        let a = wait(&mut lane).expect("first answer");
        assert_eq!(a.key, "dock:9");
        assert_eq!(a.reply, 1);
        assert_eq!(taken.load(Ordering::SeqCst), 1, "the refused job never ran");
        let b = wait(&mut lane).expect("second answer");
        assert_eq!((b.key.as_str(), b.reply), ("lists:9", 3));
        assert_eq!(lane.stats().sent, 2);
    }

    /// A surface that CLOSED between submit and answer: `bump` makes the answer stale, so `poll`
    /// drops it (the next surface must never adopt it) and the key is free again.
    #[test]
    fn an_answer_for_a_closed_surface_is_dropped() {
        let mut lane: Lane<u32> = Lane::new("t-epoch");
        let (hold, gate) = channel::<()>();
        assert!(lane.submit(key("poll", 4), move || {
            let _ = gate.recv();
            7
        }));
        lane.bump(); // the card closed (the console relocked / the surface went away)
        assert_eq!(lane.inflight(), 0, "bump frees every key");
        assert_eq!(lane.generation(), 1);
        let _ = hold.send(());
        // Give the worker time to deliver, then poll: the stale answer must not come out.
        for _ in 0..100 {
            assert!(lane.poll().is_none(), "a stale answer is never handed to the caller");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for _ in 0..2_000 {
            lane.poll();
            if lane.stats().dropped == 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(lane.stats().dropped, 1, "the answer was seen and dropped");
        assert_eq!(lane.stats().landed, 0);
        // The surface reopened: the same key is usable again, under the new generation.
        assert!(lane.submit(key("poll", 4), || 8));
        let l = wait(&mut lane).expect("the fresh answer");
        assert_eq!((l.reply, l.generation), (8, 1));
    }

    /// The worker WAKES the loop: one byte lands in the self-pipe `xhost::wait_input` polls, so the
    /// answer is adopted on the next iteration instead of the next clock tick.
    #[test]
    fn the_worker_wakes_the_input_wait() {
        let Some(fd) = super::super::evmap_wake::read_fd() else {
            eprintln!("SKIP: the wake pipe is disabled (DASHGO_KIOSK_EVMAP_POLL=1)");
            return;
        };
        super::super::evmap_wake::drain(); // start clean
        let mut lane: Lane<u8> = Lane::new("t-wake");
        assert!(lane.submit(key("wake", 1), || 1));
        let _ = wait(&mut lane).expect("answer");
        // The byte is written after the answer is queued, so give the worker its turn.
        let mut ready = false;
        for _ in 0..2_000 {
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: one initialised `pollfd`, no timeout: a pure readiness probe.
            let rc = unsafe { libc::poll(&mut p, 1, 0) };
            if rc > 0 && p.revents & libc::POLLIN != 0 {
                ready = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        super::super::evmap_wake::drain();
        assert!(ready, "the lane's answer must wake the loop's input wait");
    }

    /// The real thing, once: a loopback request on the lane does not block the caller, and the
    /// answer is the server's own body. (The only test here that opens a socket; 127.0.0.1 only.)
    #[test]
    fn a_loopback_request_runs_off_the_calling_thread() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            if let Ok((mut c, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = c.read(&mut buf);
                std::thread::sleep(std::time::Duration::from_millis(150)); // a SLOW server
                let body = "{\"ok\":true}";
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        let mut lane: Lane<Result<Vec<u8>, String>> = Lane::new("t-loop");
        let t0 = std::time::Instant::now();
        assert!(lane.submit(key("real", port), move || {
            crate::data::http::get(port, "/api/probe", 4096).map_err(|e| e.0)
        }));
        let submit_ms = t0.elapsed().as_millis();
        assert!(submit_ms < 100, "submit must not wait for the server (took {submit_ms} ms)");
        let l = wait(&mut lane).expect("the loopback answer");
        let body = String::from_utf8(l.reply.expect("2xx")).expect("utf8");
        assert_eq!(body, "{\"ok\":true}");
        assert!(l.ms >= 100, "the answer really waited for the slow server ({} ms)", l.ms);
    }
}
