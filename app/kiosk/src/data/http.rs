//! Tiny blocking HTTP/1.1 GET client for the local Dash-Go control server (S1).
//!
//! D27: the kiosk does NO TLS and NO internet egress. This client only ever dials the literal
//! address `127.0.0.1:<port>` (it never touches a resolver, so a poisoned /etc/hosts cannot
//! redirect it), speaks plain HTTP/1.1, sends `Connection: close`, and caps the response size.
//! It understands exactly the two framings the Go control server emits: `Content-Length` and
//! `chunked` (chunked wins when both headers are present, like every real HTTP client).

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

use super::httpframe::{decode_chunked, find_subslice};

#[path = "http_stream.rs"]
pub mod http_stream;
/// The streaming client's public names stay reachable as `data::http::…` (listsync and the tests
/// were written against this module before FX44 moved the code one level down).
pub use http_stream::{get_stream, Polled, Stream};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(1500);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long one `get_stream` poll waits for bytes before reporting "nothing yet".
pub const STREAM_POLL: Duration = Duration::from_millis(100);
const MAX_HEAD_BYTES: usize = 16 * 1024;
/// FX39: the largest body [`Stream`] will de-frame into its read buffer. An SSE event is a few
/// hundred bytes; a chunk size (or a close-framed body with no Content-Length) that claims more
/// than this is a protocol violation, and the alternative is growing a Vec until the 512 MB device
/// gives up. The caller reconnects, exactly as it does on a dropped stream.
const MAX_STREAM_BYTES: usize = 1024 * 1024;
/// FX39: how long ONE UI-facing request may take, connect excluded, headers and body together.
/// `READ_TIMEOUT` bounds a SILENT server only; a peer that dribbles a byte every 4.9 s used to hold
/// the frame thread 5 s per read, unbounded. Loopback answers in single-digit ms; 3 s is the cap.
pub(crate) const TOTAL_DEADLINE: Duration = Duration::from_secs(3);
/// FX44 (the FX39 residual): how long the HEADER phase of [`get_stream`] may take. Each read was
/// armed with `READ_TIMEOUT` alone, so a peer that dribbled one header byte every 4.9 s held the
/// SSE thread for `MAX_HEAD_BYTES` x 4.9 s (~22 h) before the cap tripped. The BODY is deliberately
/// NOT bounded this way — an idle `text/event-stream` is meant to wait minutes — only the promise
/// that a response has STARTED is.
pub(crate) const HEAD_DEADLINE: Duration = TOTAL_DEADLINE;

/// Everything that can go wrong on a GET, as a message (per-source kept, never fatal — see
/// [`super::load`]).
#[derive(Debug)]
pub struct HttpError(pub String);

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for HttpError {}

/// A parsed response: status line code, the headers FX85c reads (`Cache-Control`, `Retry-After`),
/// and the framed body bytes. Header names are lowercased once, values kept verbatim.
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// The first header named `name` (case-insensitive), trimmed.
    pub fn header(&self, name: &str) -> Option<&str> {
        let want = name.to_ascii_lowercase();
        self.headers.iter().find(|(k, _)| *k == want).map(|(_, v)| v.trim())
    }
}

/// GET `http://127.0.0.1:<port><path>` and return the body, erroring on any non-200 status.
/// `max_bytes` caps the RAW bytes read (headers included) — an oversized response never lands.
pub fn get(port: u16, path: &str, max_bytes: usize) -> Result<Vec<u8>, HttpError> {
    if !path.starts_with('/') || path.contains([' ', '\r', '\n']) {
        return Err(HttpError(format!("invalid request path {path:?}")));
    }
    let addr = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), port);
    let mut stream = TcpStream::connect_timeout(&addr.into(), CONNECT_TIMEOUT).map_err(|e| HttpError(format!("connect {addr}: {e}")))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| HttpError(format!("write timeout setup: {e}")))?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).and_then(|()| stream.flush()).map_err(|e| HttpError(format!("request write: {e}")))?;
    let raw = read_raw(&mut stream, max_bytes, READ_TIMEOUT, TOTAL_DEADLINE)?;
    let resp = parse_response(&raw)?;
    if resp.status != 200 {
        let snip = String::from_utf8_lossy(&resp.body[..resp.body.len().min(160)]);
        return Err(HttpError(format!("HTTP {} for {path}: {snip}", resp.status)));
    }
    Ok(resp.body)
}

/// POST `body` (JSON bytes) to `http://127.0.0.1:<port><path>` and return the response body.
///
/// The write half of the same client: identical dialling rule (literal `127.0.0.1:<port>`, no
/// resolver, no TLS), `Connection: close`, any non-200 is an error carrying the body snippet.
/// Only T6-C6's display-sleep client uses it so far (`/api/display/off|on`); the Go server
/// answers those with a JSON body, which the caller may ignore.
pub fn post_json(port: u16, path: &str, body: &[u8], max_bytes: usize) -> Result<Vec<u8>, HttpError> {
    if !path.starts_with('/') || path.contains([' ', '\r', '\n']) {
        return Err(HttpError(format!("invalid request path {path:?}")));
    }
    let addr = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), port);
    let mut stream = TcpStream::connect_timeout(&addr.into(), CONNECT_TIMEOUT).map_err(|e| HttpError(format!("connect {addr}: {e}")))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| HttpError(format!("write timeout setup: {e}")))?;
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut req = head.into_bytes();
    req.extend_from_slice(body);
    stream.write_all(&req).and_then(|()| stream.flush()).map_err(|e| HttpError(format!("request write: {e}")))?;
    let raw = read_raw(&mut stream, max_bytes, READ_TIMEOUT, TOTAL_DEADLINE)?;
    let resp = parse_response(&raw)?;
    if resp.status != 200 {
        let snip = String::from_utf8_lossy(&resp.body[..resp.body.len().min(160)]);
        return Err(HttpError(format!("HTTP {} for {path}: {snip}", resp.status)));
    }
    Ok(resp.body)
}

/// GET `path` with an explicit READ TIMEOUT, returning the STATUS too. The OAuth display long poll
/// answers 404 for "nothing armed" (`oauth_display.go:146-166`), which is a normal answer, not an
/// error; and the server holds the request for up to 30 s, so the default 5 s read timeout is far
/// too short. Same dialling rule as [`get`]: literal `127.0.0.1:<port>`, no resolver, no TLS.
pub fn get_status(port: u16, path: &str, max_bytes: usize, read_timeout: Duration) -> Result<Response, HttpError> {
    if !path.starts_with('/') || path.contains([' ', '\r', '\n']) {
        return Err(HttpError(format!("invalid request path {path:?}")));
    }
    let addr = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), port);
    let mut stream = TcpStream::connect_timeout(&addr.into(), CONNECT_TIMEOUT).map_err(|e| HttpError(format!("connect {addr}: {e}")))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| HttpError(format!("write timeout setup: {e}")))?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).and_then(|()| stream.flush()).map_err(|e| HttpError(format!("request write: {e}")))?;
    // The long poll's patience IS its read timeout (35 s, `oauthqr::LONG_POLL_READ`): the total is
    // that plus the dial, so the caller's own deadline still governs and nothing is shortened.
    let raw = read_raw(&mut stream, max_bytes, read_timeout, read_timeout.saturating_add(CONNECT_TIMEOUT))?;
    parse_response(&raw)
}

/// GET `path` and return the WHOLE answer — status, headers and body — without judging the code.
///
/// FX85c: the radar tile proxy answers `429` with a JSON body that is the only signal the
/// per-minute budget is spent (`radar_tile.go:130`), and `200` carries the tile's own
/// `Cache-Control` (`radar_tile.go:212`, `tile_cache.go:writeTile`). [`get`]'s error-on-non-200
/// and header-dropping made both unreadable. Same dialling rule: literal `127.0.0.1:<port>`, no
/// resolver, no TLS, `Connection: close`, `max_bytes` cap.
pub fn get_full(port: u16, path: &str, max_bytes: usize) -> Result<Response, HttpError> {
    if !path.starts_with('/') || path.contains([' ', '\r', '\n']) {
        return Err(HttpError(format!("invalid request path {path:?}")));
    }
    let addr = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), port);
    let mut stream = TcpStream::connect_timeout(&addr.into(), CONNECT_TIMEOUT).map_err(|e| HttpError(format!("connect {addr}: {e}")))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| HttpError(format!("write timeout setup: {e}")))?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: image/png,image/*;q=0.9\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).and_then(|()| stream.flush()).map_err(|e| HttpError(format!("request write: {e}")))?;
    let raw = read_raw(&mut stream, max_bytes, READ_TIMEOUT, TOTAL_DEADLINE)?;
    parse_response(&raw)
}

/// Read one whole response body off `stream` (the caller has already sent the request), capping the
/// RAW bytes read — headers included — and the TOTAL wall clock at `total` (FX39). Each read is
/// re-armed with what is LEFT of `total`, so a dribbling peer cannot stretch it past the deadline.
pub(crate) fn read_raw(stream: &mut TcpStream, max_bytes: usize, per_read: Duration, total: Duration) -> Result<Vec<u8>, HttpError> {
    let started = Instant::now();
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        let left = total.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(HttpError(format!("no complete response within {}ms ({} bytes so far)", total.as_millis(), raw.len())));
        }
        let budget = if left < per_read { left } else { per_read };
        stream.set_read_timeout(Some(budget)).map_err(|e| HttpError(format!("read timeout setup: {e}")))?;
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.len() > max_bytes {
                    return Err(HttpError(format!("response exceeds {max_bytes} byte cap")));
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted) => continue,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                // The last read's budget WAS the remainder of `total`, so a stall at the deadline is
                // the deadline (a dribbler), and only a stall inside it is a silent server.
                if started.elapsed() >= total {
                    return Err(HttpError(format!("no complete response within {}ms ({} bytes so far)", total.as_millis(), raw.len())));
                }
                return Err(HttpError(format!("read timeout after {} bytes", raw.len())));
            }
            Err(e) => return Err(HttpError(format!("read: {e}"))),
        }
    }
    Ok(raw)
}

/// Split raw response bytes into status + framed body (no status check here — tests and
/// callers decide). Header names are matched case-insensitively.
pub fn parse_response(raw: &[u8]) -> Result<Response, HttpError> {
    let head_end = find_subslice(raw, b"\r\n\r\n").ok_or_else(|| HttpError("not an HTTP response (no header terminator)".into()))?;
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or_default();
    if !version.starts_with("HTTP/1.") {
        return Err(HttpError(format!("bad status line {status_line:?}")));
    }
    let status: u16 = parts.next().and_then(|p| p.parse().ok()).ok_or_else(|| HttpError(format!("bad status line {status_line:?}")))?;
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        let name = name.trim().to_ascii_lowercase();
        match name.as_str() {
            "transfer-encoding" => chunked = value.to_ascii_lowercase().contains("chunked"),
            "content-length" => content_length = Some(value.trim().parse().unwrap_or(usize::MAX)),
            _ => {}
        }
        headers.push((name, value.trim().to_string()));
    }
    let body = &raw[head_end + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else if let Some(n) = content_length {
        if body.len() < n {
            return Err(HttpError(format!("short body: Content-Length {n}, got {}", body.len())));
        }
        body[..n].to_vec()
    } else {
        body.to_vec() // connection-close framing (Go never sends this, but it is legal)
    };
    Ok(Response { status, headers, body })
}
