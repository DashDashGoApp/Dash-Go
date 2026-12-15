//! F10 — the WRITE half of the loopback client, with request headers and a status-preserving
//! result.
//!
//! [`super::http`] gives us `get` (200-only) and `post_json` (200-only, no headers). Dashboard
//! Control's writes need two things those do not offer:
//! * an `X-Dashboard-Token` header on the request (`control-api.js:62`), and
//! * the STATUS CODE of a failed write, because 401 `{"error":"locked"}` is a *state*
//!   ("ask for the PIN"), not a generic error (`control-api.js:18`).
//!
//! So this module returns the raw [`Response`] for every status and lets
//! [`super::auth`] classify it. The dialling rule is unchanged (D27): a literal
//! `127.0.0.1:<port>`, plain HTTP/1.1, `Connection: close`, no resolver, no TLS, a hard byte cap
//! on the response. Only `POST`, `PUT` and `DELETE` are exposed — reads stay on `http::get`.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::time::Duration;

use super::http::{parse_response, HttpError, Response};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(1500);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);

/// The HTTP verbs Dashboard Control uses (1.5.26 never sends `PATCH`). `Get` is the token-carrying
/// READ: 1.5.26's `api()` attaches `X-Dashboard-Token` to GETs too (`control-api.js:62`), which the
/// 200-only `http::get` helper cannot do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
        }
    }
}

/// Send one request and hand back status + framed body for ANY status code.
///
/// `body` is sent only for `POST`/`PUT` (a `DELETE` carries none, like `fetch` with no body);
/// `headers` are appended verbatim after the fixed loopback head. An empty body is still framed
/// with `Content-Length: 0` so the server never waits for it.
pub fn send(
    port: u16,
    method: Method,
    path: &str,
    body: Option<&[u8]>,
    headers: &[(&str, &str)],
    max_bytes: usize,
) -> Result<Response, HttpError> {
    if !path.starts_with('/') || path.contains([' ', '\r', '\n']) {
        return Err(HttpError(format!("invalid request path {path:?}")));
    }
    if headers.iter().any(|(k, v)| k.contains(['\r', '\n', ':']) || v.contains(['\r', '\n'])) {
        return Err(HttpError("invalid request header".into()));
    }
    let addr = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), port);
    let mut stream = TcpStream::connect_timeout(&addr.into(), CONNECT_TIMEOUT)
        .map_err(|e| HttpError(format!("connect {addr}: {e}")))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| HttpError(format!("write timeout setup: {e}")))?;
    let payload: &[u8] = match method {
        Method::Delete | Method::Get => &[],
        _ => body.unwrap_or(&[]),
    };
    let mut head = format!(
        "{} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n",
        method.as_str()
    );
    if !payload.is_empty() || (method != Method::Delete && method != Method::Get) {
        head.push_str("Content-Type: application/json\r\n");
        head.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let mut req = head.into_bytes();
    req.extend_from_slice(payload);
    stream.write_all(&req).and_then(|()| stream.flush()).map_err(|e| HttpError(format!("request write: {e}")))?;
    // FX39: the read loop is `http::read_raw` now — one cap, one per-read budget and one TOTAL
    // deadline (a dribbling server used to hold a console write open 5 s per read, forever).
    let raw = super::http::read_raw(&mut stream, max_bytes, READ_TIMEOUT, super::http::TOTAL_DEADLINE)?;
    parse_response(&raw)
}
