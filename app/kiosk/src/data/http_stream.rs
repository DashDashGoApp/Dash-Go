//! FX44: the STREAMING half of the loopback client (`text/event-stream`), split out of `http.rs`
//! so that file stays inside its 400-line guard. [`get_stream`] dials exactly like
//! [`super::http::get`] — literal `127.0.0.1:<port>`, plain HTTP/1.1, no resolver, no TLS — and
//! hands back the response BODY as it arrives: the Go handler flushes without a Content-Length, so
//! the response is `Transfer-Encoding: chunked` and [`Stream`] de-chunks it incrementally.
//!
//! Two budgets, and they are NOT the same one:
//! * the HEADER phase is bounded by [`HEAD_DEADLINE`] (FX44, the FX39 residual) — a peer that
//!   dribbles the header one byte at a time used to re-arm `READ_TIMEOUT` per read and hold the
//!   thread until the 16 KB cap;
//! * the BODY is bounded by nothing but [`STREAM_POLL`] per read: an idle event stream is meant to
//!   sit for minutes, and the caller decides when to give up.
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::time::Instant;

use crate::data::httpframe::find_subslice;
use crate::data::http::{HttpError, CONNECT_TIMEOUT, HEAD_DEADLINE, MAX_HEAD_BYTES, MAX_STREAM_BYTES, READ_TIMEOUT, STREAM_POLL, WRITE_TIMEOUT};

/// Outcome of one non-blocking-ish [`Stream::read_poll`].
#[derive(Debug, PartialEq, Eq)]
pub enum Polled {
    /// Bytes appended to the caller's buffer.
    Data(usize),
    /// No bytes yet (the socket reached its poll timeout) — the stream is still alive.
    Empty,
    /// The peer closed / the body is complete.
    Closed,
}

/// A live `text/event-stream` body: the streaming counterpart of [`get`], used by T6-C7.
///
/// Same dialling rule as [`get`]: literal `127.0.0.1:<port>`, plain HTTP/1.1, no resolver, no
/// TLS. The Go handler flushes without a Content-Length, so the response is
/// `Transfer-Encoding: chunked`; this type de-chunks incrementally and hides the framing.
/// A 200 with any other framing (Content-Length, connection-close) is accepted too, because a
/// stub server in tests is free to send either.
pub struct Stream {
    sock: TcpStream,
    raw: Vec<u8>,
    out: Vec<u8>,
    mode: Mode,
    chunk_left: usize,
    /// Bytes still owed of the CRLF that terminates a chunk (may arrive split across reads).
    tail_left: usize,
    /// Bytes still owed by a Content-Length body (`usize::MAX` = until close).
    plain_left: usize,
    closed: bool,
}

enum Mode {
    Chunked,
    Plain,
}

impl Stream {
    /// One bounded read. `buf` receives the next body bytes; `Polled::Empty` means "poll again
    /// later" and `Polled::Closed` means the body ended — the caller reconnects.
    pub fn read_poll(&mut self, buf: &mut [u8]) -> std::io::Result<Polled> {
        if !self.out.is_empty() {
            return Ok(Polled::Data(self.take(buf)));
        }
        if self.closed {
            return Ok(Polled::Closed);
        }
        let mut tmp = [0u8; 8192];
        loop {
            match self.sock.read(&mut tmp) {
                Ok(0) => {
                    self.closed = true;
                    // A connection-close stream still delivers whatever it decoded first.
                    return Ok(if self.out.is_empty() { Polled::Closed } else { Polled::Data(self.take(buf)) });
                }
                Ok(n) => {
                    self.raw.extend_from_slice(&tmp[..n]);
                    self.decode()?;
                    if !self.out.is_empty() {
                        return Ok(Polled::Data(self.take(buf)));
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(Polled::Empty),
                Err(e) => return Err(e),
            }
        }
    }

    fn take(&mut self, buf: &mut [u8]) -> usize {
        let n = self.out.len().min(buf.len());
        buf[..n].copy_from_slice(&self.out[..n]);
        self.out.drain(..n);
        n
    }

    fn decode(&mut self) -> std::io::Result<()> {
        match self.mode {
            Mode::Plain => {
                let n = self.raw.len().min(self.plain_left);
                if self.out.len() + n > MAX_STREAM_BYTES {
                    self.closed = true;
                    return Err(std::io::Error::new(ErrorKind::InvalidData, format!("stream body over {MAX_STREAM_BYTES} bytes")));
                }
                self.out.extend_from_slice(&self.raw[..n]);
                self.raw.drain(..n);
                self.plain_left -= n;
                if self.plain_left == 0 {
                    self.closed = true;
                }
            }
            Mode::Chunked => loop {
                if self.tail_left > 0 {
                    let n = self.tail_left.min(self.raw.len());
                    self.raw.drain(..n);
                    self.tail_left -= n;
                    if self.tail_left > 0 {
                        return Ok(()); // the CRLF itself was split across reads
                    }
                }
                if self.chunk_left > 0 {
                    let n = self.chunk_left.min(self.raw.len());
                    self.out.extend_from_slice(&self.raw[..n]);
                    self.raw.drain(..n);
                    self.chunk_left -= n;
                    if self.chunk_left == 0 {
                        self.tail_left = 2; // the CRLF after the chunk data
                    }
                    if self.chunk_left > 0 {
                        return Ok(()); // need more bytes
                    }
                    continue;
                }
                let Some(eol) = find_subslice(&self.raw, b"\r\n") else { return Ok(()) };
                let line = String::from_utf8_lossy(&self.raw[..eol]).into_owned();
                self.raw.drain(..eol + 2);
                let size = line.split(';').next().unwrap_or("").trim();
                match usize::from_str_radix(size, 16) {
                    Ok(0) => {
                        self.closed = true;
                        return Ok(());
                    }
                    // A size line near usize::MAX is not a 16-exabyte chunk: it is a broken (or
                    // hostile) stream, and `chunk_left` would otherwise grow `out` without bound.
                    Ok(n) if n <= MAX_STREAM_BYTES => self.chunk_left = n,
                    Ok(n) => {
                        self.closed = true;
                        return Err(std::io::Error::new(ErrorKind::InvalidData, format!("chunk of {n} bytes over {MAX_STREAM_BYTES}")));
                    }
                    Err(_) => {
                        self.closed = true; // a broken chunk line ends the stream; reconnect
                        return Ok(());
                    }
                }
            },
        }
        Ok(())
    }
}

/// GET `http://127.0.0.1:<port><path>` and hand back the response BODY as it arrives.
///
/// Only a 200 is a stream; any other status is an error carrying the body snippet (same shape
/// as [`get`]). The read timeout is the poll budget ([`STREAM_POLL`] by default): an idle
/// stream returns `Polled::Empty` rather than blocking, so the caller can honour its own idle
/// deadline, debounce timer and suspend flag.
pub fn get_stream(port: u16, path: &str) -> Result<Stream, HttpError> {
    if !path.starts_with('/') || path.contains([' ', '\r', '\n']) {
        return Err(HttpError(format!("invalid request path {path:?}")));
    }
    let addr = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), port);
    let mut sock = TcpStream::connect_timeout(&addr.into(), CONNECT_TIMEOUT).map_err(|e| HttpError(format!("connect {addr}: {e}")))?;
    sock.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| HttpError(format!("write timeout setup: {e}")))?;
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
    );
    sock.write_all(req.as_bytes()).and_then(|()| sock.flush()).map_err(|e| HttpError(format!("request write: {e}")))?;

    // Headers: read until the blank line, bounded by MAX_HEAD_BYTES **and by HEAD_DEADLINE**
    // (FX44): each read is armed with what is LEFT of the deadline, so a peer that dribbles the
    // header one byte at a time cannot stretch the wait past it (the silent-server case
    // `READ_TIMEOUT` already covered).
    let started = Instant::now();
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    let head_end = loop {
        if let Some(p) = find_subslice(&raw, b"\r\n\r\n") {
            break p;
        }
        if raw.len() > MAX_HEAD_BYTES {
            return Err(HttpError("stream header exceeds cap".into()));
        }
        let left = HEAD_DEADLINE.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(HttpError(format!("no stream headers within {}ms ({} bytes so far)", HEAD_DEADLINE.as_millis(), raw.len())));
        }
        sock.set_read_timeout(Some(left.min(READ_TIMEOUT))).map_err(|e| HttpError(format!("read timeout setup: {e}")))?;
        match sock.read(&mut buf) {
            Ok(0) => return Err(HttpError("stream closed before headers".into())),
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                // The last read's budget WAS the remainder of the deadline, so a stall here is the
                // deadline itself: the response never started.
                return Err(HttpError(format!("no stream headers within {}ms ({} bytes so far)", HEAD_DEADLINE.as_millis(), raw.len())));
            }
            Err(e) => return Err(HttpError(format!("read headers: {e}"))),
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let mut parts = status_line.splitn(3, ' ');
    if !parts.next().unwrap_or_default().starts_with("HTTP/1.") {
        return Err(HttpError(format!("bad status line {status_line:?}")));
    }
    let status: u16 = parts.next().and_then(|p| p.parse().ok()).ok_or_else(|| HttpError(format!("bad status line {status_line:?}")))?;
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "transfer-encoding" => chunked = value.to_ascii_lowercase().contains("chunked"),
                "content-length" => content_length = value.trim().parse().ok(),
                _ => {}
            }
        }
    }
    let body = raw[head_end + 4..].to_vec();
    if status != 200 {
        let snip = String::from_utf8_lossy(&body[..body.len().min(160)]).into_owned();
        return Err(HttpError(format!("HTTP {status} for {path}: {snip}")));
    }
    sock.set_read_timeout(Some(STREAM_POLL)).map_err(|e| HttpError(format!("poll timeout setup: {e}")))?;
    let (mode, plain_left) = if chunked { (Mode::Chunked, 0) } else { (Mode::Plain, content_length.unwrap_or(usize::MAX)) };
    let mut s = Stream { sock, raw: body, out: Vec::new(), mode, chunk_left: 0, tail_left: 0, plain_left, closed: false };
    s.decode().map_err(|e| HttpError(format!("decode: {e}")))?;
    Ok(s)
}
