//! F22i — the Messages page's LIVE half (`#ctrlpage-content`): the eight `data-lazy` cards'
//! first-open reads, every write the JS issues, and the form/OSK state.
//!
//! Sources, quoted (tag v1.5.26):
//! * personal — `renderCtrlComp` (`control-content-osk.js:122-180`): `GET /api/compliments` after
//!   `reconcileDefaultMessages()` (`:112-119`, once per session), rows `origin==="custom"` (`:131`).
//! * defaults — `renderCtrlBuiltins` (`:202-260`): same GET + `POST /api/compliments/defaults/*`.
//! * temp / scheduled — `control-message-schedules.js:1-146`.
//! * birthdays / celebrations — `control-special-feeds.js:22-109`.
//! * feeds / sources — `control-special-feeds.js:200-198`.
//!
//! NAMED BRIEF DELTAS (the JS is authoritative): no UI calls `/api/compliments/{import,
//! clear-defaults,restore-defaults}` or `/api/temporary-messages/update`, and there is NO API-key
//! entry field (`d.keyEnv` only feeds a hint, `control-special-feeds.js:138-142`). None is painted.
use serde_json::{json, Value};

use crate::data::auth::AuthError;
use crate::kiosk::apps::control::Control;

use super::control_content_form::{Form, RECURRENCE};
use super::control_content_write::{delete, find, save, sched_save, temp_add, Done};

/// The eight cards, in `app/index.html:114-121` order.
pub const SECTIONS: [(&str, &str); 8] = [
    ("Personal messages", "content"),
    ("Temporary messages", "tempmsg"),
    ("Scheduled messages", "schedmsg"),
    ("Birthdays", "birthdays"),
    ("Celebrations", "celebrations"),
    ("Default messages", "builtins"),
    ("Jokes / Quotes / Facts", "feeds"),
    ("Feed providers & API keys", "sources"),
];

/// One card's fetched payload plus its `ctrlSetError` text.
#[derive(Default)]
pub struct Card {
    pub data: Option<Value>,
    pub err: Option<String>,
}

/// The page's live state.
pub struct ContentState {
    /// 0 personal, 1 temporary, 2 scheduled, 3 birthdays, 4 celebrations, 5 defaults,
    /// 6 feeds, 7 sources. `None` = never opened (no read, no body — `data-lazy`).
    pub cards: [Card; 8],
    /// The personal-messages search field (`oskInput("search…")`, `:135`).
    pub search: crate::kiosk::textfield::TextField,
    pub form: Option<Form>,
    /// FX67-1: the live `#osk` panel for this page's fields (`control_content_osk`).
    pub osk: super::control_content_osk::Seam,
    /// `keys`/`allKeys` sent with `defaults/toggle` and `defaults/remove-all` (`:252,227`).
    pub builtins: Vec<Value>,
    /// The `Default messages` drawer (`details.builtinlistdrawer`) and the provider-details one.
    pub drawer: bool,
    pub providers_open: bool,
    /// `removedDefaults` bookkeeping from the last compliments read.
    pub removed: Vec<String>,
    pub cleared: bool,
    /// `_defaultsReconciled` (`control-content-osk.js:111`).
    reconciled: bool,
    /// A confirm-armed button (`dashConfirmTap`): `(tag, armed_at_ms)`.
    pub armed: Option<(String, i64)>,
}

impl Default for ContentState {
    fn default() -> ContentState {
        ContentState {
            cards: Default::default(),
            // `oskSetSubmit(search,"Done",()=>drawList())` (`control-content-osk.js:136`).
            search: crate::kiosk::textfield::TextField::new("search…", "", crate::kiosk::textfield::Mode::Text)
                .submit_label("Done"),
            form: None,
            osk: super::control_content_osk::Seam::new(),
            builtins: crate::data::default_builtins::values(), // `defaultBuiltins()`: app constants
            drawer: false,
            providers_open: false,
            removed: Vec::new(),
            cleared: false,
            reconciled: false,
            armed: None,
        }
    }
}

/// `normMsgText` (`control-content-osk.js:103`).
pub(super) fn norm_text(v: &str) -> String {
    v.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

impl ContentState {
    /// The painter's view of this state.
    pub fn model(&self) -> crate::scene_build::control_content::ContentModel<'_> {
        crate::scene_build::control_content::ContentModel {
            cards: &self.cards,
            search: &self.search,
            form: self.form.as_ref(),
            builtins: &self.builtins,
            drawer: self.drawer,
            providers_open: self.providers_open,
            removed: &self.removed,
            cleared: self.cleared,
            // FX67-1: the focused field paints its live value + caret (1.5.26's `input.oskfield`
            // while `.oskfocus` is on it).
            osk: self.osk_view(),
        }
    }

    pub fn loaded(&self, sec: usize) -> bool {
        self.cards.get(sec).and_then(|c| c.data.as_ref()).is_some()
    }

    /// `auth.get_json_auth` with the console's token; a locked answer re-shows the PIN pad.
    fn get(&mut self, c: &mut Control, path: &str) -> Result<Value, AuthError> {
        c.auth.get_json_auth(path)
    }

    pub(super) fn post(&mut self, c: &mut Control, path: &str, body: &Value) -> Result<Value, AuthError> {
        c.auth.post_json_auth(path, body)
    }

    /// The same write with the body's exact bytes (1.5.26's key order).
    pub(super) fn post_raw(&mut self, c: &mut Control, path: &str, raw: &str) -> Result<Value, AuthError> {
        c.auth.post_raw_auth(path, raw)
    }

    /// One card's first read (never re-run for a card that already holds a body: 1.5.26 builds a
    /// `data-lazy` body ONCE and never evicts it).
    pub fn load(&mut self, c: &mut Control, sec: usize) {
        if sec >= 8 {
            return;
        }
        if self.loaded(sec) {
            return;
        }
        if sec == 0 || sec == 5 {
            self.reconcile(c);
        }
        let paths = [
            "/api/compliments",
            "/api/temporary-messages",
            "/api/scheduled-messages",
            "/api/birthdays",
            "/api/celebrations",
            "/api/compliments",
            "/api/message-sources",
            "/api/message-sources",
        ];
        match self.get(c, paths[sec]) {
            Ok(v) => {
                if sec == 0 || sec == 5 {
                    self.remember_defaults(&v);
                }
                self.cards[sec].data = Some(v);
                self.cards[sec].err = None;
                // The temporary card's form is part of the card itself (it is not an editor that a
                // button opens: `renderCtrlTempMessages` always paints it, `:11-27`).
                if sec == 1 && self.form.as_ref().is_none_or(|f| f.sec != 1) {
                    self.form = Some(Form::build(1, &Value::Null, c.now_ms));
                }
            }
            Err(AuthError::Locked) => c.relock(),
            Err(e) => {
                let what = match sec {
                    0 => "Message editing",
                    1 => "Temporary messages",
                    2 => "Scheduled messages",
                    3 => "Birthdays",
                    4 => "Celebrations",
                    5 => "Default messages",
                    6 | 7 => "Feed providers & API keys",
                    _ => "",
                };
                self.cards[sec].err = Some(format!("{what} is unavailable right now. {}", e.message()));
            }
        }
    }

    /// `defaultBuiltins()`/`removedDefaults` from a `/api/compliments` payload.
    fn remember_defaults(&mut self, v: &Value) {
        self.removed = v
            .get("removedDefaults")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(norm_text)).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        self.cleared = v.get("defaultsCleared").and_then(Value::as_bool).unwrap_or(false);
    }

    /// `reconcileDefaultMessages()` (`:112-119`): once per session, then cache the answer.
    fn reconcile(&mut self, c: &mut Control) {
        if self.reconciled {
            return;
        }
        self.reconciled = true;
        if let Ok(v) = self.post(c, "/api/compliments/reconcile-defaults", &json!({ "messages": self.builtins })) {
            self.cards[0].data = Some(v);
        }
    }

    /// A write's outcome: the JS's `ctrlMsg` text, then the card re-read. `Err` is `ctrlMsg(e.message)`.
    pub(super) fn after(&mut self, c: &mut Control, sec: usize, msg: &str) -> String {
        // `loadCompliments()` (the dashboard's own re-read) is the loader's job; the card itself is
        // re-fetched because the write changed it (`renderCtrl*` after every mutation).
        self.cards[sec].data = None;
        self.load(c, sec);
        msg.to_string()
    }

    /// Confirm-armed press (`dashConfirmTap(del,{duration:3000,...})`): the first press arms, a
    /// second press of the SAME tag within 3 s fires.
    pub(super) fn armed_ok(&mut self, tag: &str, now_ms: i64) -> bool {
        match self.armed.take() {
            Some((t, at)) if t == tag && now_ms - at <= 3000 => true,
            Some(_) => false,
            None => {
                self.armed = Some((tag.to_string(), now_ms));
                false
            }
        }
    }
}

/// One press on the Messages page (`sec:content:*`, `msg:*`, `osk:*`).
pub fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Done> {
    if let Some(rest) = tag.strip_prefix("sec:content:") {
        let idx = rest.parse::<usize>().unwrap_or(usize::MAX);
        let open = c.content_open != Some(idx);
        c.content_open = if open { Some(idx) } else { None };
        if open {
            let mut st = c.content.take().unwrap_or_default();
            st.load(c, idx);
            c.content = Some(st);
        }
        return Some(Done::rebuild());
    }
    if !tag.starts_with("msg:") && !tag.starts_with("osk:") {
        return None;
    }
    if c.content.is_none() {
        c.content = Some(ContentState::default());
    }
    let mut st = c.content.take().unwrap_or_default();
    let done = act(c, &mut st, tag, now_ms);
    c.content = Some(st);
    done
}

fn act(c: &mut Control, st: &mut ContentState, tag: &str, now_ms: i64) -> Option<Done> {
    // FX67-1: the live `#osk` panel's caps edit the focused field and its enter runs that field's
    // own `oskSetSubmit` button (`shared-osk.js:70-81,207`).
    if let Some(d) = super::control_content_osk::on_tap(c, st, tag, now_ms) {
        return Some(d);
    }
    let (kind, rest) = tag.trim_start_matches("msg:").split_once(':').unwrap_or((tag.trim_start_matches("msg:"), ""));
    let num = |s: &str| s.parse::<i64>().ok();
    match kind {
        // ---- personal messages (card 0) ----
        "search" => {
            st.focus_target(super::control_content_osk::Target::Search, now_ms);
            Some(Done::rebuild())
        }
        "add" => {
            st.form = Some(Form::build(0, &Value::Null, c.now_ms));
            Some(Done::rebuild())
        }
        "edit" => {
            let row = find(&st.cards[0].data, num(rest));
            st.form = Some(Form::build(0, &row, c.now_ms));
            Some(Done::rebuild())
        }
        "save" => Some(save(c, st, now_ms)),
        "cancel" => {
            st.form = None;
            Some(Done::rebuild())
        }
        "weight" => {
            if let (Some(f), Some(w)) = (st.form.as_mut(), num(rest)) {
                f.weight = w;
            }
            Some(Done::rebuild())
        }
        "focus" => {
            if let Some(i) = rest.parse::<usize>().ok() {
                st.focus_target(super::control_content_osk::Target::Field(i), now_ms);
            }
            Some(Done::rebuild())
        }
        "del" => {
            let id = num(rest)?;
            if !st.armed_ok(tag, now_ms) {
                return Some(Done::rebuild());
            }
            Some(delete(c, st, 0, "/api/compliments/delete", id, "Message removed."))
        }
        // ---- temporary (1) ----
        "dur" => {
            if let (Some(f), Some(d)) = (st.form.as_mut(), num(rest)) {
                f.dur = d;
            }
            Some(Done::rebuild())
        }
        "temp-add" => Some(temp_add(c, st)),
        "temp-del" => {
            let id = num(rest)?;
            Some(delete(c, st, 1, "/api/temporary-messages/delete", id, "Temporary message removed."))
        }
        // ---- scheduled (2) ----
        "sched-add" => {
            st.form = Some(Form::build(2, &Value::Null, c.now_ms));
            Some(Done::rebuild())
        }
        "sched-edit" => {
            let row = find(&st.cards[2].data, num(rest));
            st.form = Some(Form::build(2, &row, c.now_ms));
            Some(Done::rebuild())
        }
        "sched-save" => Some(sched_save(c, st)),
        "sched-del" => {
            let id = num(rest)?;
            Some(delete(c, st, 2, "/api/scheduled-messages/delete", id, "Scheduled message removed."))
        }
        "rec" => {
            if let Some(f) = st.form.as_mut()
                && RECURRENCE.iter().any(|(k, _)| *k == rest) {
                    f.rec = rest.to_string();
                }
            Some(Done::rebuild())
        }
        "day" => {
            if let (Some(f), Some(i)) = (st.form.as_mut(), rest.parse::<usize>().ok())
                && i < 7 {
                    f.days[i] = !f.days[i];
                }
            Some(Done::rebuild())
        }
        "wk" => {
            if let (Some(f), Some(n)) = (st.form.as_mut(), num(rest)) {
                f.iw = n;
            }
            Some(Done::rebuild())
        }
        "mo" => {
            if let (Some(f), Some(n)) = (st.form.as_mut(), num(rest)) {
                f.im = n;
            }
            Some(Done::rebuild())
        }
        // ---- birthdays (3) / celebrations (4) ----
        "bday-add" => {
            st.form = Some(Form::build(3, &Value::Null, c.now_ms));
            Some(Done::rebuild())
        }
        "bday-edit" => {
            let row = find(&st.cards[3].data, num(rest));
            st.form = Some(Form::build(3, &row, c.now_ms));
            Some(Done::rebuild())
        }
        "bday-del" => {
            let id = num(rest)?;
            if !st.armed_ok(tag, now_ms) {
                return Some(Done::rebuild());
            }
            Some(delete(c, st, 3, "/api/birthdays/delete", id, "Birthday removed."))
        }
        "celeb-add" => {
            st.form = Some(Form::build(4, &Value::Null, c.now_ms));
            Some(Done::rebuild())
        }
        "celeb-edit" => {
            let row = find(&st.cards[4].data, num(rest));
            st.form = Some(Form::build(4, &row, c.now_ms));
            Some(Done::rebuild())
        }
        "bday-save" => Some(super::control_content_write::bday_save(c, st)),
        "celeb-save" => Some(super::control_content_write::celeb_save(c, st)),
        "celeb-del" => {
            let id = num(rest)?;
            if !st.armed_ok(tag, now_ms) {
                return Some(Done::rebuild());
            }
            Some(delete(c, st, 4, "/api/celebrations/delete", id, "Celebration removed."))
        }
        // ---- default messages (5) ----
        "drawer" | "restore-all" | "hide-all" | "toggle" => super::control_content_write::defaults_act(c, st, kind, rest, tag, now_ms),
        // ---- feeds (6) / sources (7) ----
        "refresh" | "feed-edit" | "feed-save" | "feed-del" | "src" | "save-sel" | "providers" => {
            super::control_content_write::feeds_act(c, st, kind, rest, tag, now_ms)
        }
        _ => None,
    }
}
