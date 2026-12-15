//! F15 — the Family Message Board as a PURE state machine over the `/api/family-board` payload.
//!
//! Every branch is 1.5.26 (`app/ui/family-board.js` at tag v1.5.26):
//! * `openFamilyBoard` (`:169`) resets `view:board`, the form, the confirm panel and every inbox
//!   field, then `load()`s;
//! * `render()` (`:165`) paints one of TAB / FORM / confirm;
//! * `renderForm`'s Save endpoint pick (`:124`) — add → `/notes/add`, restore → `/notes/restore`,
//!   else `/notes/update`;
//! * Escape (`bindShell`, `:173`) pops the confirm, then the form, then an inbox prompt/composer,
//!   then closes;
//! * the four tabs (`:165`) and their resets (`showAllActive` cleared on a tab switch).
use serde_json::Value;

use crate::data::family_api::{self as api, Board};
use crate::render::Replay;
use crate::time::tz::Zone;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View { Board, Inboxes, Archive, Settings }

impl View {
    pub fn id(self) -> &'static str { match self { View::Board => "board", View::Inboxes => "inboxes", View::Archive => "archive", View::Settings => "settings" } }
    pub fn label(self) -> &'static str { match self { View::Board => "Household Board", View::Inboxes => "Inboxes", View::Archive => "Archive", View::Settings => "Settings" } }
    pub fn all() -> [View; 4] { [View::Board, View::Inboxes, View::Archive, View::Settings] }
}

/// What one press asks the live loop to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    None,
    Rebuild,
    Close,
    /// A PUBLIC write (`request(path,payload)`), body EXACTLY as 1.5.26 builds it.
    Write { path: String, body: Value },
    /// A private-inbox write through the session token (captured when the press resolved — the
    /// lock clears `state.inbox` and still must send the token it held, `releaseInbox`, `:51-52`).
    Inbox { path: String, body: Value, token: String },
    /// `inboxUnlock(person,pin)` — POST the public unlock, then load the inbox.
    Unlock { person_id: String, pin: String },
}

/// One answer off the board's request lane (FX51). The variant says which 1.5.26 `await` it
/// settles, so the frame thread — never the worker — decides what the answer MEANS.
pub enum Reply {
    /// `mutate`'s `accept(await request(path, payload))` (`family-board.js:100-112`).
    Write(Result<Value, String>),
    /// `inboxMutate`'s `state.inbox = {...state.inbox, ...data}` (`:113-118`).
    Inbox(Result<Value, String>),
    /// `inboxUnlock`'s first POST: `(port, personId, the unlock's own answer)` — the port is what
    /// phase 2 dials (`:60,65-73`).
    Unlock(u16, String, Result<Value, String>),
    /// `inboxLoad` — phase 2, with the token the unlock minted (`:60`).
    Load(Result<Value, String>),
}

/// `state.form` (`:35-39`): the draft of an add / edit / restore.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub mode: &'static str,
    pub id: String,
    pub text: String,
    pub priority: String,
    pub pinned: bool,
    pub expiration: Value,
}

/// `state.inbox` once unlocked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InboxState {
    pub person: Value,
    pub token: String,
    pub mode: String,
    pub inbox: Vec<Value>,
    pub archive: Vec<Value>,
    pub sent: Vec<Value>,
}

/// `state.inboxDraft` (`:128`).
#[derive(Clone, Debug, PartialEq)]
pub struct Draft { pub recipient: String, pub text: String, pub priority: String }

pub struct FamilyApp {
    pub board: Board,
    pub view: View,
    pub form: Option<Form>,
    /// `state.confirm` — `(id, message)` for the household delete panel.
    pub confirm: Option<(String, String)>,
    pub show_all: bool,
    /// `state.inboxPrompt` — `(person, pin)`.
    pub prompt: Option<(Value, String)>,
    pub inbox: Option<InboxState>,
    pub draft: Option<Draft>,
    /// `state.inboxConfirm` — `(id, message)`.
    pub inbox_confirm: Option<(String, String)>,
    pub status: String,
    pub busy: bool,
    /// FX51: the board's request lane — every write leaves the frame thread here.
    pub lane: crate::kiosk::req_lane::Lane<Reply>,
}

impl FamilyApp {
    /// `openFamilyBoard` with a loaded payload: every transient field resets.
    pub fn open(board: Board) -> FamilyApp {
        let mut a = FamilyApp {
            board, view: View::Board, form: None, confirm: None, show_all: false, prompt: None,
            inbox: None, draft: None, inbox_confirm: None, status: String::new(), busy: false,
            lane: crate::kiosk::req_lane::Lane::new("family"),
        };
        a.count_status();
        a
    }

    /// The body build for this state, under the ACTIVE theme (F25-4b).
    pub fn build_body_themed(&self, key: &str, r: [f64; 4], z: &Zone, now: i64, theme: &str, rp: &mut Replay) -> crate::scene_build::family::FamilyBody {
        crate::scene_build::family::build_themed(key, r, self, z, now, theme, rp)
    }

    /// [`build_body_themed`] at the real viewport width (`@media(max-width:760px)` rows).
    #[allow(clippy::too_many_arguments)]
    pub fn build_body_themed_at(&self, key: &str, r: [f64; 4], z: &Zone, now: i64, theme: &str, vw: f64, rp: &mut Replay) -> crate::scene_build::family::FamilyBody {
        crate::scene_build::family::build_themed_at(key, r, self, z, now, theme, vw, rp)
    }

    fn count_status(&mut self) {
        let n = self.board.active().len();
        // `family-board.js:46`: `${count} active household message${count===1?"":"s"}.`
        self.status = format!("{n} active household message{}.", if n == 1 { "" } else { "s" });
    }

    /// `draftFor(note,restore)` (`:21-24`).
    pub fn draft_for(note: Option<&Value>, restore: bool) -> (String, String, bool, Value) {
        let text = note.and_then(|n| n.get("text")).map(js_text).unwrap_or_default();
        let priority = if note.and_then(|n| n.get("priority")).and_then(Value::as_str) == Some("urgent") { "urgent" } else { "normal" }.to_string();
        let pinned = note.and_then(|n| n.get("pinned")).map(js_truthy).unwrap_or(false);
        let expires = note.and_then(|n| n.get("expiresAt")).map(js_text).unwrap_or_default();
        let exp = if !expires.is_empty() && !restore {
            let mut e = api::empty_expiration();
            e["kind"] = Value::String("keep".into());
            e["expiresAt"] = Value::String(expires);
            e
        } else { api::empty_expiration() };
        (text, priority, pinned, exp)
    }

    fn start_form(&mut self, mode: &'static str, note: Option<&Value>, restore: bool) {
        let (text, priority, pinned, expiration) = Self::draft_for(note, restore);
        let id = note.and_then(|n| n.get("id")).map(js_text).unwrap_or_default();
        self.form = Some(Form { mode, id, text, priority, pinned, expiration });
        self.confirm = None;
    }

    /// `renderForm`'s endpoint pick (`:124`).
    pub fn save_endpoint(&self) -> &'static str {
        match self.form.as_ref().map(|f| f.mode) {
            Some("add") => "/api/family-board/notes/add",
            Some("restore") => "/api/family-board/notes/restore",
            _ => "/api/family-board/notes/update",
        }
    }

    /// The Save body with the live field value (the keyboard owns the text; `None` keeps the draft).
    pub fn save_body(&self, field: Option<&str>) -> Value {
        let Some(f) = self.form.as_ref() else { return Value::Null };
        let text = field.unwrap_or(&f.text);
        api::note_body(text, &f.priority, f.pinned, &f.expiration, &f.id)
    }

    /// The typed text, so a later rebuild keeps what the keyboard shows.
    pub fn set_text(&mut self, text: &str) { if let Some(f) = self.form.as_mut() { f.text = text.to_string(); } }

    /// `tap(tag)`: every control the body painted, by its hit tag.
    pub fn tap(&mut self, tag: &str) -> Act {
        if tag == "close" { return Act::Close }
        if let Some(rest) = tag.strip_prefix("tab:") {
            self.view = match rest { "inboxes" => View::Inboxes, "archive" => View::Archive, "settings" => View::Settings, _ => View::Board };
            self.form = None; self.confirm = None; self.show_all = false; self.draft = None;
            self.prompt = None; self.inbox_confirm = None;
            return Act::Rebuild;
        }
        if let Some(rest) = tag.strip_prefix("note:") {
            let (what, id) = rest.split_once(':').unwrap_or((rest, ""));
            return self.note_action(what, id);
        }
        if let Some(rest) = tag.strip_prefix("msg:") {
            let (what, id) = rest.split_once(':').unwrap_or((rest, ""));
            return self.msg_action(what, id);
        }
        match tag {
            "add" => { self.start_form("add", None, false); Act::Rebuild }
            "more" => { self.show_all = true; Act::Rebuild }
            "prio:urgent" | "prio:normal" => { if let Some(f) = self.form.as_mut() { f.priority = tag[5..].into(); } Act::Rebuild }
            "pin" => { if let Some(f) = self.form.as_mut() { f.pinned = !f.pinned; } Act::Rebuild }
            "save" => Act::Rebuild, // the session turns this into a Write via `save_body`
            "cancel" => { self.form = None; Act::Rebuild }
            // The panel stays PAINTED until `accept` clears it on success (`mutate`'s try,
            // `family-board.js:105-107`): a rejected delete keeps the card and its buttons, which is
            // what 1.5.26's catch leaves on the glass.
            "confirm:delete" => {
                let Some((id, _)) = self.confirm.clone() else { return Act::None };
                Act::Write { path: "/api/family-board/notes/delete".into(), body: api::id_body(&id) }
            }
            "confirm:keep" => { self.confirm = None; Act::Rebuild }
            "settings:toggle" => {
                let next = !self.board.alerts_enabled();
                Act::Write { path: "/api/family-board/settings".into(), body: api::settings_body(next) }
            }
            "inbox:lock" => {
                let token = self.inbox.as_ref().map(|i| i.token.clone()).unwrap_or_default();
                self.inbox = None; self.draft = None; self.prompt = None; self.inbox_confirm = None;
                if token.is_empty() { Act::Rebuild } else { Act::Inbox { path: "/api/family-board/inboxes/lock".into(), body: api::empty_body(), token } }
            }
            "compose" => { self.draft = Some(Draft { recipient: String::new(), text: String::new(), priority: "normal".into() }); Act::Rebuild }
            "cancelcompose" => { self.draft = None; Act::Rebuild }
            "send" => {
                let Some(d) = self.draft.clone() else { return Act::None };
                Act::Inbox { path: "/api/family-board/messages".into(), body: api::message_body(&d.recipient, &d.text, &d.priority), token: self.inbox_token() }
            }
            "inboxcancel" => { self.inbox_confirm = None; Act::Rebuild }
            "inboxdelete" => {
                let Some((id, _)) = self.inbox_confirm.clone() else { return Act::None };
                self.inbox_confirm = None;
                Act::Inbox { path: api::message_path(&id, "delete"), body: api::empty_body(), token: self.inbox_token() }
            }
            _ => {
                if let Some(rest) = tag.strip_prefix("exp:") { return self.exp_choice(rest) }
                if let Some(rest) = tag.strip_prefix("preset:") {
                    let (amount, unit) = rest.split_once(':').unwrap_or((rest, "minutes"));
                    if let Some(f) = self.form.as_mut() {
                        let mut e = f.expiration.clone();
                        e["kind"] = Value::String("duration".into());
                        e["amount"] = Value::String(amount.into());
                        e["unit"] = Value::String(unit.into());
                        f.expiration = e;
                    }
                    return Act::Rebuild;
                }
                if let Some(rest) = tag.strip_prefix("unlock:")
                    && let Some(p) = self.board.inboxes.iter().find(|p| p.get("id").map(js_text).as_deref() == Some(rest)).cloned() {
                        if p.get("protected").map(js_truthy).unwrap_or(false) {
                            self.prompt = Some((p, String::new()));
                            return Act::Rebuild;
                        }
                        return Act::Unlock { person_id: rest.to_string(), pin: String::new() };
                    }
                if let Some(rest) = tag.strip_prefix("inbox:mode:") {
                    if let Some(i) = self.inbox.as_mut() { i.mode = rest.to_string(); }
                    self.draft = None; self.inbox_confirm = None;
                    return Act::Rebuild;
                }
                if let Some(rest) = tag.strip_prefix("recipient:") {
                    if let Some(d) = self.draft.as_mut() { d.recipient = rest.to_string(); }
                    return Act::Rebuild;
                }
                if let Some(rest) = tag.strip_prefix("dprio:") {
                    if let Some(d) = self.draft.as_mut() { d.priority = rest.to_string(); }
                    return Act::Rebuild;
                }
                if let Some(rest) = tag.strip_prefix("pin:") {
                    if let Some((_, pin)) = self.prompt.as_mut() { pin.push_str(rest); }
                    return Act::Rebuild;
                }
                if let Some(rest) = tag.strip_prefix("unlocknow:") {
                    let Some((p, pin)) = self.prompt.clone() else { return Act::None };
                    let id = p.get("id").map(js_text).unwrap_or_else(|| rest.to_string());
                    // The card stays up while the unlock is out (`state.inboxPrompt` is cleared only
                    // by the success path, `:71`); a rejected PIN leaves it, with the status line
                    // carrying the server's own words (`:73`).
                    return Act::Unlock { person_id: id, pin };
                }
                Act::None
            }
        }
    }

    fn exp_choice(&mut self, kind: &str) -> Act {
        let Some(f) = self.form.as_mut() else { return Act::None };
        let previous = f.expiration.get("expiresAt").cloned().unwrap_or_else(|| Value::String(String::new()));
        if kind != "keep" && f.expiration.get("kind").and_then(Value::as_str) != Some(kind) {
            let mut e = api::empty_expiration();
            e["kind"] = Value::String(kind.into());
            e["expiresAt"] = previous;
            f.expiration = e;
        }
        Act::Rebuild
    }

    /// A household-row action (`noteRow`, `:126-140`).
    fn note_action(&mut self, what: &str, id: &str) -> Act {
        match what {
            "ack" => Act::Write { path: "/api/family-board/notes/acknowledge".into(), body: api::id_body(id) },
            "edit" => {
                let note = self.find_note(id);
                self.start_form("edit", note.as_ref(), false);
                Act::Rebuild
            }
            "restore" => {
                let note = self.find_note(id);
                self.start_form("restore", note.as_ref(), true);
                Act::Rebuild
            }
            "archive" => Act::Write { path: "/api/family-board/notes/archive".into(), body: api::id_body(id) },
            "delete" | "delperm" => {
                let msg = if what == "delete" { "Delete this family note permanently?" } else { "Delete this archived family note permanently?" };
                if what == "delperm" { self.start_form("restore", self.find_note(id).as_ref(), true); }
                self.confirm = Some((id.to_string(), msg.to_string()));
                Act::Rebuild
            }
            _ => Act::None,
        }
    }

    pub fn find_note(&self, id: &str) -> Option<Value> {
        self.board.notes().into_iter().find(|n| n.get("id").map(js_text).as_deref() == Some(id))
    }

    /// A private-row action (`privateRow`, `:145-158`).
    fn msg_action(&mut self, what: &str, id: &str) -> Act {
        match what {
            "withdraw" | "archive" | "restore" => Act::Inbox { path: api::message_path(id, what), body: api::empty_body(), token: self.inbox_token() },
            "delmsg" => {
                let name = self.inbox.as_ref().and_then(|i| i.person.get("name")).map(js_text).unwrap_or_else(|| "this".into());
                self.inbox_confirm = Some((id.to_string(), format!("Delete this archived private message from {name}’s inbox? The sender’s Sent history stays unchanged.")));
                Act::Rebuild
            }
            _ => Act::None,
        }
    }

    /// Apply a public write's response (`accept(await request(...))`).
    pub fn accept(&mut self, resp: Option<Value>) -> bool {
        let Some(v) = resp else { return false };
        self.board.apply(&v);
        self.form = None;
        self.confirm = None;
        self.count_status();
        true
    }

    /// Merge a private-inbox response (`state.inbox = {...state.inbox, ...data}`).
    pub fn accept_inbox(&mut self, resp: Option<Value>) -> bool {
        let Some(v) = resp else { return false };
        let mut i = self.inbox.take().unwrap_or_default();
        if let Some(p) = v.get("person") { i.person = p.clone(); }
        if let Some(t) = v.get("inboxToken").and_then(Value::as_str) { i.token = t.to_string(); }
        if let Some(m) = v.get("mode").and_then(Value::as_str) { i.mode = m.to_string(); }
        for (k, slot) in [("inbox", &mut i.inbox), ("archive", &mut i.archive), ("sent", &mut i.sent)] {
            if let Some(a) = v.get(k).and_then(Value::as_array) { *slot = a.clone(); }
        }
        self.inbox = Some(i);
        self.draft = None;
        self.inbox_confirm = None;
        true
    }

    /// `inboxUnlock`'s success half: the person + token the unlock answered with.
    pub fn unlock_result(&mut self, resp: Option<Value>) -> bool {
        let Some(v) = resp else { return false };
        let person = v.get("person").cloned().unwrap_or(Value::Null);
        let token = v.get("inboxToken").and_then(Value::as_str).unwrap_or("").to_string();
        self.inbox = Some(InboxState { person, token, mode: "inbox".into(), ..Default::default() });
        self.prompt = None;
        true
    }

    pub fn inbox_token(&self) -> String { self.inbox.as_ref().map(|i| i.token.clone()).unwrap_or_default() }

    pub fn inbox_person(&self) -> Option<Value> { self.inbox.as_ref().map(|i| i.person.clone()) }

    /// Escape precedence (`bindShell`'s keydown, `:173`): confirm → form → inbox prompt/composer →
    /// close. False = nothing consumed it here.
    pub fn escape(&mut self) -> bool {
        if self.confirm.take().is_some() { return true }
        if self.form.take().is_some() { return true }
        if self.prompt.take().is_some() || self.draft.take().is_some() || self.inbox_confirm.take().is_some() { return true }
        false
    }
}

/// `String(v==null?"":v)` without the trim the core helpers apply to text fields.
pub fn js_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// JS `!!value` with the JSON coercions the payload can carry.
pub fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}
