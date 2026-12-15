//! FX51 — the FAMILY BOARD's request lane: every 1.5.26 `await` in `mutate` / `inboxUnlock` /
//! `inboxMutate` / `inboxLoad` (`app/ui/family-board.js:60,64-73,100-118`) leaves the frame thread
//! here, and its answer is adopted once per frame.
//!
//! The pending paint is 1.5.26's own, never invented optimism: `mutate` writes `Saving…` into
//! `#familyboard-status` and keeps the form/confirm cards up (`:101-108`); `inboxUnlock` writes
//! `Unlocking inbox…` and keeps the PIN card (`:64`), then `inboxLoad` writes `Opening private
//! inbox…` (`:60`) and settles on `<name>’s private inbox is open.`; `inboxMutate` writes
//! `Saving private message…` (`:113`). A rejection paints the server's own `error` line (else
//! [`family_api::UNAVAILABLE`], `:33`, `:107`, `:115`) and leaves every field, the form and the
//! confirm panel exactly as the household typed them — `accept` only runs on a 2xx.
//!
//! ONE surface key (`state.busy`, `:64,100,113`): the board's writes are phases of one sequence, so
//! a second submit while one is out is refused rather than queued. The `Unlock` phase is two
//! requests — the public unlock, then the token'd `GET …/inboxes/<id>` — and the frame thread starts
//! the second one when the first answer lands (the token only exists in that answer).
use serde_json::Value;

use crate::data::family_api;
use crate::kiosk::apps::family::{js_text, FamilyApp, Reply};
use crate::kiosk::req_lane;

/// `setStatus("Saving…")` (`family-board.js:107`).
pub const SAVING: &str = "Saving\u{2026}";
/// `setStatus("Saving private message…")` (`:113`).
pub const SAVING_PRIVATE: &str = "Saving private message\u{2026}";
/// `setStatus("Unlocking inbox…")` (`:64`).
pub const UNLOCKING: &str = "Unlocking inbox\u{2026}";
/// `setStatus("Opening private inbox…")` (`:60`).
pub const OPENING: &str = "Opening private inbox\u{2026}";
/// The three catches' fallbacks (`:108`, `:73`, `:115`).
pub const SAVE_FAILED: &str = "Could not save family note.";
pub const UNLOCK_FAILED: &str = "Could not unlock this inbox.";
pub const PRIVATE_FAILED: &str = "Could not save private message.";
/// `POST /api/family-board/inboxes/unlock` (`:65`).
const UNLOCK_PATH: &str = "/api/family-board/inboxes/unlock";

/// How many answers this lane has folded into a board (the loop gate's witness that a press which
/// used to block is now adopted per frame).
static ADOPTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// How many answers the lane has adopted, process-wide.
pub fn adopted() -> u32 { ADOPTED.load(std::sync::atomic::Ordering::Relaxed) }

impl FamilyApp {
    /// The lane key: the board is ONE surface, so every phase shares it.
    fn lane_key(port: u16) -> req_lane::Key { req_lane::key("family-board", port) }

    /// Hand one job to the lane and paint the pending line in the SAME frame. `false` = a request
    /// is already out (`if(state.busy)return`) or the worker is gone: nothing was sent, and the
    /// picture is untouched.
    fn go<F>(&mut self, port: u16, pending: &str, job: F) -> bool
    where
        F: FnOnce() -> Reply + Send + 'static,
    {
        if self.busy || !self.lane.submit(Self::lane_key(port), job) {
            return false;
        }
        self.busy = true;
        self.status = pending.to_string();
        true
    }

    /// `mutate(path, payload, success)`'s POST (`:100-112`).
    pub fn begin_write(&mut self, port: u16, path: &str, body: &Value) -> bool {
        let (p, b) = (path.to_string(), body.clone());
        self.go(port, SAVING, move || Reply::Write(family_api::post_reason(port, &p, &b)))
    }

    /// `inboxMutate(path, payload, success)`'s POST with the session token (`:113-118`).
    pub fn begin_inbox(&mut self, port: u16, path: &str, body: &Value, token: &str) -> bool {
        let (p, b, t) = (path.to_string(), body.clone(), token.to_string());
        self.go(port, SAVING_PRIVATE, move || Reply::Inbox(family_api::post_token_reason(port, &p, &b, &t)))
    }

    /// `inboxUnlock(person, pin)`'s first POST (`:65`).
    pub fn begin_unlock(&mut self, port: u16, person_id: &str, pin: &str) -> bool {
        let (pid, body) = (person_id.to_string(), family_api::unlock_body(person_id, pin));
        self.go(port, UNLOCKING, move || Reply::Unlock(port, pid, family_api::post_reason(port, UNLOCK_PATH, &body)))
    }

    /// `inboxLoad()` — phase 2, with the token the unlock minted (`:60`).
    pub fn begin_load(&mut self, port: u16, person_id: &str, token: &str) -> bool {
        let (pid, t) = (person_id.to_string(), token.to_string());
        self.go(port, OPENING, move || Reply::Load(family_api::inbox_load_reason(port, &pid, &t)))
    }

    /// The frame thread's adoption: drain the lane, apply each answer in 1.5.26's own words, and
    /// start the next phase of an unlock. `true` = the picture moved (the caller repaints).
    pub fn poll_lane(&mut self) -> bool {
        let mut moved = false;
        // `let … else` (not `while let`): the arm below SUBMITS the next phase, so the lane guard
        // must be released before the body runs.
        loop {
            let Some(l) = self.lane.poll() else { break };
            moved = true;
            self.adopt(l);
        }
        moved
    }

    /// TEST / one-shot door: block (bounded) for the next answer and fold it. The frame loop never
    /// calls this — [`Self::poll_lane`] is its once-per-frame `try_recv`.
    pub fn wait_lane(&mut self, ms: u64) -> bool {
        let Some(l) = self.lane.wait_for(ms) else { return false };
        self.adopt(l);
        true
    }

    /// One answer, in 1.5.26's own words.
    fn adopt(&mut self, l: req_lane::Landed<Reply>) {
        self.busy = false;
        ADOPTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match l.reply {
            Reply::Write(Ok(v)) => {
                self.accept(Some(v));
            }
            Reply::Write(Err(e)) => self.status = err(&e, SAVE_FAILED),
            Reply::Inbox(Ok(v)) => {
                if !self.accept_inbox(Some(v)) {
                    self.status = PRIVATE_FAILED.to_string();
                }
            }
            Reply::Inbox(Err(e)) => self.status = err(&e, PRIVATE_FAILED),
            Reply::Unlock(port, pid, Ok(v)) => {
                if self.unlock_result(Some(v)) {
                    let token = self.inbox_token();
                    self.begin_load(port, &pid, &token);
                } else {
                    self.status = UNLOCK_FAILED.to_string();
                }
            }
            Reply::Unlock(_, _, Err(e)) => self.status = err(&e, UNLOCK_FAILED),
            Reply::Load(Ok(v)) => {
                if self.accept_inbox(Some(v)) {
                    let who = self.inbox.as_ref().and_then(|i| i.person.get("name")).map(js_text).unwrap_or_default();
                    self.status = format!("{who}\u{2019}s private inbox is open.");
                } else {
                    self.status = UNLOCK_FAILED.to_string();
                }
            }
            Reply::Load(Err(e)) => self.status = err(&e, UNLOCK_FAILED),
        }
    }
}

/// The server's line, else the catch's fallback (`error.message||"…"`).
fn err(e: &str, fallback: &str) -> String {
    if e.is_empty() { fallback.to_string() } else { e.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejection_paints_the_servers_own_line() {
        assert_eq!(err("Family Message Board is unavailable", SAVE_FAILED), "Family Message Board is unavailable");
        assert_eq!(err("", SAVE_FAILED), SAVE_FAILED);
    }
}
