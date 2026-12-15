//! F10 — authenticated writes to the local Dash-Go control server, ported from 1.5.26's
//! `control-api.js`.
//!
//! ## The 1.5.26 contract this module reproduces
//! * **One header, one token.** `api()` adds `X-Dashboard-Token: CTRL_TOKEN` to EVERY request when
//!   the token is non-empty (`app/ui/js/control-api.js:62`); the token itself lives in
//!   `sessionStorage["dashboardControlToken"]` (`control-core.js:27`) — i.e. **in memory for the
//!   life of the page, never on disk**. This client keeps it in a `String` field and has no
//!   persistence API at all, so it cannot outlive the process.
//! * **The lock is optional.** With no PIN installed the Go server's `tokenOK` returns true for
//!   any token (`internal/auth/service.go:45-49`), so writes need no token and no prompt.
//! * **401 `{"error":"locked"}` means “ask for the PIN”.** `ctrlHandleLockedApi`
//!   (`control-api.js:18`) fires only on `status === 401 && error === "locked"`: it clears the
//!   token, removes the sessionStorage entry and shows the PIN lock. This client clears the token
//!   and reports [`AuthError::Locked`]. Any OTHER failure (including the `423` the font routes
//!   use) is reported, never treated as a lock.
//! * **Unlock.** `POST /api/lock/unlock {pin}` returns `{ok, token, timeout, timeoutLabel, ttl}`
//!   (`http_routes_public_post.go:85-104`). A wrong PIN answers `401 {"error":"wrong passcode"}`
//!   and the control shows `Wrong passcode. Try again.`; a lockout answers
//!   `429 {"error":"too many wrong passcode attempts; try again in Ns", lockout:true,
//!   lockoutRemaining}` and the control counts the seconds down (`control-location-lock.js:296-330`).
//! * **No automatic retry in 1.5.26.** The browser drops the failed action: the PIN panel is shown
//!   and the page is re-rendered (`control-lifecycle.js:25`). A NATIVE kiosk can keep the user's
//!   edit, so [`AuthClient::write_with_pin`] offers an explicit retry-after-unlock; the plain
//!   helpers ([`AuthClient::post_json_auth`] …) keep the 1.5.26 behaviour and surface `Locked` to
//!   the caller.
//!
//! ## Which routes are locked (Go side, tag v1.5.26)
//! `handlePost` runs `handlePublicPost` FIRST (`http_routes_post.go:24`), then the token gate
//! `!tokenOK(X-Dashboard-Token)` → `401 locked` (`:31-33`). So:
//! * locked: `/api/settings`, the whole Control surface, `/api/lock/config|heartbeat|change`, …
//! * public: todo, chore wheel, family board, maintenance, routines, health-warning silence, the
//!   `/api/lock/{unlock,revoke,set,message-action}` routes, and calendar writeback **unless**
//!   `calendarWritebackRequirePIN()` is on.
//! A route that does not need a token ignores it, so attaching the header everywhere is safe.

use serde_json::Value;

use super::http::HttpError;
use super::http_auth::{self, Method};

/// The header 1.5.26 sends (`control-api.js:62`).
pub const TOKEN_HEADER: &str = "X-Dashboard-Token";
/// `/api/lock/unlock` (`http_routes_public_post.go:85`).
pub const UNLOCK_PATH: &str = "/api/lock/unlock";
/// Default response cap for a write (control payloads are small; a 4 MiB ceiling leaves room).
pub const WRITE_MAX_BYTES: usize = 4 << 20;

/// Why a write did not land. `Display` carries the message 1.5.26 would have shown
/// (`j.error || "HTTP <status>"`, `control-api.js:62`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthError {
    /// `401 {"error":"locked"}` (or the caller asked for a PIN and the pad was dismissed).
    /// The token has already been cleared — the next write must pass the PIN again.
    Locked,
    /// `/api/lock/unlock` answered `wrong passcode`; the token is unchanged (still empty).
    WrongPin(String),
    /// `/api/lock/unlock` answered `429` with `lockoutRemaining` seconds.
    Lockout { seconds: u32, message: String },
    /// Any other non-2xx answer: the server's own message plus its status.
    Http { status: u16, message: String },
    /// The connection itself failed (server down, timeout, over the byte cap).
    Transport(String),
}

impl AuthError {
    pub fn message(&self) -> String {
        match self {
            AuthError::Locked => "locked".into(),
            AuthError::WrongPin(m) | AuthError::Lockout { message: m, .. } | AuthError::Http { message: m, .. } => m.clone(),
            AuthError::Transport(m) => m.clone(),
        }
    }
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}
impl std::error::Error for AuthError {}

/// What `/api/lock/unlock` returned on success — the fields `showPinLock` reads
/// (`control-location-lock.js:301`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unlock {
    pub token: String,
    pub timeout: String,
    pub timeout_label: String,
    pub ttl: u32,
}

/// The in-memory session token holder plus the write helpers.
///
/// One per kiosk process. There is deliberately no `save`/`load`: 1.5.26 keeps the token in
/// `sessionStorage` precisely so it dies with the page, and a native process must not persist a
/// credential where a later reader (or a capture fixture) could find it.
#[derive(Clone, Debug)]
pub struct AuthClient {
    port: u16,
    token: String,
    max_bytes: usize,
}

impl AuthClient {
    pub fn new(port: u16) -> AuthClient {
        AuthClient { port, token: String::new(), max_bytes: WRITE_MAX_BYTES }
    }

    /// The live token, or `""` when the kiosk has not unlocked yet (1.5.26's `CTRL_TOKEN`).
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn has_token(&self) -> bool {
        !self.token.is_empty()
    }

    /// Test seam only: seed the in-memory token (the capture harness's `CTRL_TOKEN`).
    #[doc(hidden)]
    pub fn set_token_for_test(&mut self, t: &str) {
        self.token = t.to_string();
    }

    /// Adopt a token the server handed back on a write (`if(r.token){ CTRL_TOKEN=r.token; … }`,
    /// `control-location-lock.js:161`) — a PIN change/revoke can rotate the session.
    pub fn set_token(&mut self, t: &str) {
        self.token = t.to_string();
    }

    /// Drop the session (401 handling, Control close, `closeCtrl` → `/api/lock/revoke`).
    pub fn clear_token(&mut self) -> String {
        std::mem::take(&mut self.token)
    }

    /// `POST /api/lock/unlock {pin}`: on success the token is kept in memory and returned.
    ///
    /// The request goes out WITHOUT the token header when none is held — the route is public
    /// (`handlePublicPost`), and 1.5.26's `api()` only adds the header when `CTRL_TOKEN` is set.
    pub fn unlock(&mut self, pin: &str) -> Result<Unlock, AuthError> {
        let body = serde_json::json!({ "pin": pin });
        let resp = http_auth::send(self.port, Method::Post, UNLOCK_PATH, Some(body.to_string().as_bytes()), &hdr_refs(&self.token), self.max_bytes)
            .map_err(|e: HttpError| AuthError::Transport(e.0))?;
        let json = parse_body(&resp.body);
        if (200..300).contains(&resp.status) {
            let token = json.get("token").and_then(Value::as_str).unwrap_or("").to_string();
            if token.is_empty() {
                return Err(AuthError::Http { status: resp.status, message: "unlock returned no token".into() });
            }
            self.token = token.clone();
            return Ok(Unlock {
                token,
                timeout: str_of(&json, "timeout"),
                timeout_label: str_of(&json, "timeoutLabel"),
                ttl: json.get("ttl").and_then(Value::as_u64).unwrap_or(0) as u32,
            });
        }
        Err(self.unlock_failure(resp.status, &json))
    }

    /// `POST path` with the token attached (`api(path,"POST",body)`).
    pub fn post_json_auth(&mut self, path: &str, body: &Value) -> Result<Value, AuthError> {
        self.send_json(Method::Post, path, Some(body))
    }

    /// `POST path` with a PRE-SERIALISED body: the console's message writes keep 1.5.26's
    /// `JSON.stringify` key order, which a `serde_json::Map` (sorted, no `preserve_order`) loses.
    pub fn post_raw_auth(&mut self, path: &str, raw: &str) -> Result<Value, AuthError> {
        let resp = http_auth::send(self.port, Method::Post, path, Some(raw.as_bytes()), &hdr_refs(&self.token), self.max_bytes)
            .map_err(|e: HttpError| AuthError::Transport(e.0))?;
        let json = parse_body(&resp.body);
        if (200..300).contains(&resp.status) {
            return Ok(json);
        }
        Err(self.classify(resp.status, &json))
    }

    /// `GET path` with the token attached — every Control READ goes through `api()`
    /// (`control-api.js:62`), which sends `X-Dashboard-Token` on GETs exactly like writes.
    pub fn get_json_auth(&mut self, path: &str) -> Result<Value, AuthError> {
        self.send_json(Method::Get, path, None)
    }

    /// `PUT path` with the token attached (1.5.26 has no PUT route; kept for app chunks that add
    /// one, and gated by the same 401 contract).
    pub fn put_json_auth(&mut self, path: &str, body: &Value) -> Result<Value, AuthError> {
        self.send_json(Method::Put, path, Some(body))
    }

    /// `DELETE path` with the token attached.
    pub fn delete_json_auth(&mut self, path: &str) -> Result<Value, AuthError> {
        self.send_json(Method::Delete, path, None)
    }

    /// The generic form of the three helpers above.
    pub fn send_json(&mut self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, AuthError> {
        let raw = body.map(|b| b.to_string());
        let resp = http_auth::send(self.port, method, path, raw.as_deref().map(str::as_bytes), &hdr_refs(&self.token), self.max_bytes)
            .map_err(|e: HttpError| AuthError::Transport(e.0))?;
        let json = parse_body(&resp.body);
        if (200..300).contains(&resp.status) {
            return Ok(json);
        }
        Err(self.classify(resp.status, &json))
    }

    /// Write, and if the server says `locked`, ask the caller for the PIN and retry ONCE.
    ///
    /// `prompt` returns `Some(pin)` when the user submitted 4–8 digits, `None` when they
    /// dismissed the pad (→ `AuthError::Locked`). A second `locked`, a wrong PIN or a lockout is
    /// returned to the caller unchanged. This is the native-kiosk extension over 1.5.26, which
    /// drops the action and re-renders Control (`control-lifecycle.js:25`).
    pub fn write_with_pin<F>(&mut self, method: Method, path: &str, body: Option<&Value>, mut prompt: F) -> Result<Value, AuthError>
    where
        F: FnMut(&AuthError) -> Option<String>,
    {
        match self.send_json(method, path, body) {
            Ok(v) => Ok(v),
            Err(AuthError::Locked) => {
                let Some(pin) = prompt(&AuthError::Locked) else { return Err(AuthError::Locked) };
                self.unlock(&pin)?;
                self.send_json(method, path, body)
            }
            Err(e) => Err(e),
        }
    }


    /// 1.5.26's `ctrlHandleLockedApi`: 401 + `error == "locked"` is the ONLY lock signal, and it
    /// clears the token. Everything else becomes an `Http` error carrying the server message.
    fn classify(&mut self, status: u16, json: &Value) -> AuthError {
        let message = error_message(json, status);
        if status == 401 && message.eq_ignore_ascii_case("locked") {
            self.token.clear();
            return AuthError::Locked;
        }
        AuthError::Http { status, message }
    }

    fn unlock_failure(&self, status: u16, json: &Value) -> AuthError {
        let message = error_message(json, status);
        let seconds = json.get("lockoutRemaining").and_then(Value::as_u64).unwrap_or(0) as u32;
        match status {
            429 if seconds > 0 => AuthError::Lockout { seconds, message },
            429 => AuthError::Lockout { seconds: 60, message },
            401 => AuthError::WrongPin(message),
            _ => AuthError::Http { status, message },
        }
    }
}

/// The one header 1.5.26 attaches when a token is held (`control-api.js:62`).
fn hdr_refs(token: &str) -> Vec<(&'static str, &str)> {
    if token.is_empty() { Vec::new() } else { vec![(TOKEN_HEADER, token)] }
}

/// `j.error || ("HTTP " + status)` (`control-api.js:62`); a non-JSON body is not an error here —
/// the status is what the caller acts on.
fn error_message(json: &Value, status: u16) -> String {
    match json.get("error").and_then(Value::as_str) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => format!("HTTP {status}"),
    }
}

fn str_of(json: &Value, key: &str) -> String {
    json.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn parse_body(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or(Value::Null)
}

/// The message the PIN pad shows for a lockout, verbatim from the Go side
/// (`http_routes_public_post.go:14`: `too many wrong passcode attempts; try again in %ss`).
pub fn lockout_message(seconds: u32) -> String {
    format!("too many wrong passcode attempts; try again in {seconds}s")
}
