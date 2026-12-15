//! Server-Sent Events framing + the pinned reconnect policy (T6-C7).
//!
//! # What the server actually sends (verified at tag v1.5.26)
//! `app/cmd/dashboard-control-server/todo_http.go:331-397` (`handleTodoStream`): a greeting
//! `event: sync.state\ndata: {}\n\n` on connect, then named frames `event: todo` (or
//! `event: sync.state`) with a JSON payload, and a `: ping\n\n` comment every 30 s
//! (`todoSSEHeartbeatInterval`). There is **no `id:` and no `retry:`** field, so resume-from-
//! Last-Event-ID and server-advertised reconnect timing do not exist here and this parser
//! ignores both if they ever appear. Go frames this response with `Transfer-Encoding: chunked`
//! (the handler flushes with no Content-Length) — `data::http::get_stream` de-chunks it, so
//! this parser only ever sees body bytes.
//!
//! The consumers on the web side are the model for the refetch rule: `lists-dock.js:169-193`
//! and `lists-actions.js:258-270` listen for exactly `todo` + `sync.state`, and every event
//! funnels through `scheduleStreamRefresh` — a **140 ms debounce** (`lists-core.js:206-214`),
//! so an event burst costs ONE cache GET, never one per frame.
//!
//! # The pinned policy (audit §5; 1.5.26 has none — the browser's EventSource default was ~3 s)
//! 1 s → 2 → 4 → 8 → 16 → 30 s cap, ±20 % jitter from a seedable RNG, **reset to 1 s as soon
//! as the greeting frame arrives** (a stream that greeted us proved the server healthy, even if
//! it dies a second later). No reconnect while suspended; one immediately on resume; an idle
//! silence longer than [`IDLE_TIMEOUT_MS`] (75 s > 2 × the 30 s ping) means the stream is dead
//! even though the socket still reads.

use std::collections::VecDeque;

/// Server heartbeat period (`todoSSEHeartbeatInterval`, todo_http.go).
pub const PING_INTERVAL_MS: u64 = 30_000;
/// Idle-read deadline: two missed pings make a silent stream dead.
pub const IDLE_TIMEOUT_MS: u64 = 75_000;
/// The web UI's burst coalescing window (`lists-core.js:206-214`).
pub const DEBOUNCE_MS: u64 = 140;
/// Reconnect ladder, milliseconds (the last entry repeats forever).
pub const BACKOFF_LADDER_MS: [u64; 6] = [1_000, 2_000, 4_000, 8_000, 16_000, 30_000];
/// Jitter is `min(base / 5, …)` either way: ±20 %.
pub const JITTER_PCT: u64 = 20;
/// A hostile or broken peer must not grow the parser without bound.
pub const MAX_PENDING_BYTES: usize = 512 * 1024;
/// FX39: the DATA buffer of one frame. `buf` is capped, but a peer that keeps sending `data:`
/// lines and never the blank line that dispatches them appends here for ever — every `data:` line
/// is a COMPLETE line, so `buf` drains after each one. A real frame is one JSON event (hundreds of
/// bytes); 64 KiB is two orders of magnitude of headroom, and past it the frame is dropped whole.
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// One dispatched event. `event` is `""` for a frame with no `event:` field (the SSE default
/// type, `message`); `data` is the multi-line data joined with `\n`, trailing newline removed
/// (spec §9.2.6).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Frame {
    pub event: String,
    pub data: String,
}

impl Frame {
    /// The greeting frame (`event: sync.state` + `data: {}`) — the only frame stamped with
    /// `data: {}`; later `sync.state` frames carry a status object.
    pub fn is_greeting(&self) -> bool {
        self.event == "sync.state" && self.data.trim() == "{}"
    }

    /// The two names the web consumers act on (`lists-dock.js:187-188`).
    pub fn is_todo_event(&self) -> bool {
        self.event == "todo" || self.event == "sync.state"
    }
}

/// Incremental `text/event-stream` parser: bytes in, complete frames out.
///
/// Dispatch happens on the blank line only, so a frame split across TCP reads (or a CRLF line
/// ending, or a trailing blank line that never arrives) can never produce a half event. Lines
/// starting with `:` are comments (the 30 s `: ping`); `id:`/`retry:`/unknown fields are
/// parsed and dropped — the pinned policy owns timing, not the server.
#[derive(Default)]
pub struct Parser {
    buf: Vec<u8>,
    event: String,
    data: String,
    data_lines: usize,
    ready: VecDeque<Frame>,
}

impl Parser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop all buffered state (a new connection always starts a new stream).
    pub fn reset(&mut self) {
        self.buf.clear();
        self.event.clear();
        self.data.clear();
        self.data_lines = 0;
        self.ready.clear();
    }

    /// Feed body bytes. Incomplete lines stay buffered for the next call.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
        let mut start = 0usize;
        while let Some(off) = self.buf[start..].iter().position(|b| *b == b'\n') {
            let end = start + off;
            let mut line = &self.buf[start..end];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            // BORROW: the line is copied before the buffer is cleared below.
            let line = String::from_utf8_lossy(line).into_owned();
            self.line(&line);
            start = end + 1;
        }
        self.buf.drain(..start);
        if self.buf.len() > MAX_PENDING_BYTES {
            // A peer that never ends a line is not a stream we can trust: drop the tail and
            // keep the loop alive (the caller reconnects on the next idle deadline).
            self.buf.clear();
            self.event.clear();
            self.data.clear();
            self.data_lines = 0;
        }
    }

    /// The next complete frame, if one was dispatched.
    pub fn poll(&mut self) -> Option<Frame> {
        self.ready.pop_front()
    }

    fn line(&mut self, line: &str) {
        if line.is_empty() {
            // Empty line = dispatch (spec §9.2.6): no data buffer, no event.
            if self.data_lines > 0 {
                let data = std::mem::take(&mut self.data);
                let end = data.len().saturating_sub(1); // drop the joined trailing '\n'
                self.ready.push_back(Frame { event: std::mem::take(&mut self.event), data: data[..end].to_string() });
            }
            self.event.clear();
            self.data.clear();
            self.data_lines = 0;
            return;
        }
        if line.starts_with(':') {
            return; // comment — `: ping` keeps the socket warm and nothing else
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = value.to_string(),
            "data" => {
                if self.data.len() + value.len() + 1 > MAX_FRAME_BYTES {
                    // Same rule as the buf overflow: a frame we cannot trust is dropped, not held.
                    self.data.clear();
                    self.data_lines = 0;
                    self.event.clear();
                    return;
                }
                self.data.push_str(value);
                self.data.push('\n');
                self.data_lines += 1;
            }
            _ => {} // id:, retry:, unknown — deliberately ignored (pinned policy)
        }
    }
}

/// Seedable xorshift64 — deterministic jitter for tests, no crate.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// Uniform in `[lo, hi]`.
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        if hi <= lo {
            return lo;
        }
        lo + self.next_u64() % (hi - lo + 1)
    }
}

/// The reconnect ladder with ±20 % jitter and a reset on a proven-healthy connection.
pub struct Backoff {
    step: usize,
    rng: Rng,
}

impl Backoff {
    pub fn new(seed: u64) -> Self {
        Self { step: 0, rng: Rng::new(seed) }
    }

    /// The greeting arrived: the next reconnect (if any) starts at 1 s again.
    pub fn reset(&mut self) {
        self.step = 0;
    }

    /// The number of consecutive failures so far (0 after a reset).
    pub fn step(&self) -> usize {
        self.step
    }

    /// Consume one ladder step and return the jittered delay.
    pub fn next_delay_ms(&mut self) -> u64 {
        let base = BACKOFF_LADDER_MS[self.step.min(BACKOFF_LADDER_MS.len() - 1)];
        if self.step < BACKOFF_LADDER_MS.len() - 1 {
            self.step += 1;
        }
        let span = base * JITTER_PCT / 100;
        self.rng.range(base - span, base + span)
    }
}

/// A one-shot debounce: `arm` (re)starts the window, `due` says the window closed.
#[derive(Default)]
pub struct Debounce {
    due_at: Option<u64>,
}

impl Debounce {
    pub fn new() -> Self {
        Self::default()
    }
    /// (Re)start the window at `now + DEBOUNCE_MS` — an event burst keeps pushing it out.
    pub fn arm(&mut self, now: u64) {
        self.due_at = Some(now.saturating_add(DEBOUNCE_MS));
    }
    pub fn due(&self, now: u64) -> bool {
        matches!(self.due_at, Some(t) if now >= t)
    }
    /// Consume the window (fire once).
    pub fn clear(&mut self) {
        self.due_at = None;
    }
    pub fn pending(&self) -> bool {
        self.due_at.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(chunks: &[&[u8]]) -> Vec<Frame> {
        let mut p = Parser::new();
        let mut out = Vec::new();
        for c in chunks {
            p.push(c);
            while let Some(f) = p.poll() {
                out.push(f);
            }
        }
        out
    }

    #[test]
    fn greeting_and_named_events() {
        let f = frames(&[b"event: sync.state\ndata: {}\n\nevent: todo\ndata: {\"n\":1}\n\n"]);
        assert_eq!(f.len(), 2);
        assert!(f[0].is_greeting() && f[0].is_todo_event());
        assert_eq!(f[1].event, "todo");
        assert_eq!(f[1].data, "{\"n\":1}");
    }

    #[test]
    fn multi_line_data_joins_with_newline_and_comments_are_ignored() {
        let f = frames(&[b": ping\n\nevent: todo\ndata: a\ndata: b\nid: 7\nretry: 3000\n\n"]);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].data, "a\nb");
        assert_eq!(f[0].event, "todo");
    }

    #[test]
    fn crlf_partial_lines_and_missing_trailing_blank_line() {
        // Split mid-line, CRLF endings, and the final frame has NO blank line yet.
        let mut p = Parser::new();
        p.push(b"event: tod");
        assert!(p.poll().is_none());
        p.push(b"o\r\ndata: {}\r\n");
        assert!(p.poll().is_none(), "no dispatch without the blank line");
        p.push(b"\r\n");
        assert_eq!(p.poll().unwrap().event, "todo");
        // A stray blank line with no data dispatches nothing.
        p.push(b"\n\n");
        assert!(p.poll().is_none());
    }

    /// FX39: a frame that never dispatches must not grow `data` without bound. `buf` was capped,
    /// but every `data:` line completes and drains, so a peer that just keeps appending grew this
    /// buffer for ever. Past the cap the frame is dropped whole and the parser stays usable.
    #[test]
    fn an_endless_data_frame_is_dropped_at_the_cap() {
        let mut p = Parser::new();
        p.push(b"event: todo\n");
        let line = format!("data: {}\n", "x".repeat(1024));
        // exactly enough 1 KiB lines to cross the cap (the crossing line drops the frame)
        for _ in 0..(MAX_FRAME_BYTES / 1024) { p.push(line.as_bytes()); }
        p.push(b"\n"); // the blank line that would dispatch it
        assert!(p.poll().is_none(), "an over-cap frame must be dropped, not dispatched");
        // the parser is still usable and a normal frame after it parses exactly
        p.push(b"event: todo\ndata: {\"n\":1}\n\n");
        let f = p.poll().expect("the next frame still dispatches");
        assert_eq!(f.event, "todo");
        assert_eq!(f.data, "{\"n\":1}");
    }

    #[test]
    fn malformed_fields_never_panic() {
        let f = frames(&[b"garbage\ndata\n\n::\n\ndata:\n\n"]);
        // "data" alone is a field with empty value -> one blank data line -> data "" -> not
        // dispatched only if no data line exists; here data_lines == 1 so data is "".
        assert_eq!(f.len(), 2, "{f:?}");
        assert_eq!(f[0].data, "");
        assert_eq!(f[0].event, "");
    }

    #[test]
    fn backoff_ladder_and_jitter_bounds() {
        let mut b = Backoff::new(42);
        for base in BACKOFF_LADDER_MS {
            let d = b.next_delay_ms();
            assert!(d >= base * 80 / 100 && d <= base * 120 / 100, "base {base} got {d}");
        }
        let d = b.next_delay_ms();
        assert!((24_000..=36_000).contains(&d), "cap holds: {d}");
    }

    #[test]
    fn backoff_resets_to_one_second() {
        let mut b = Backoff::new(7);
        for _ in 0..5 {
            b.next_delay_ms();
        }
        b.reset();
        let d = b.next_delay_ms();
        assert!((800..=1200).contains(&d), "after reset got {d}");
    }

    #[test]
    fn debounce_is_one_shot_and_extendable() {
        let mut d = Debounce::new();
        d.arm(1_000);
        assert!(!d.due(1_139) && d.due(1_140));
        d.arm(2_000); // burst extends the window
        assert!(!d.due(2_100) && d.due(2_140));
        d.clear();
        assert!(!d.pending() && !d.due(9_999));
    }
}
