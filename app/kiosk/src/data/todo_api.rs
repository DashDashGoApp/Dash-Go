//! F12-todo-api — the To Do list payload model and the WRITE calls `openListsApp("todo")` makes,
//! ported from 1.5.26 (`app/ui/lists-core.js`, `lists-actions.js`, `lists-people.js`) onto the
//! control server's Go todo routes.
//!
//! # Routes (quoted, tag `v1.5.26`)
//! * `GET  /api/todo/status` — `lists-core.js:53` → `refreshStatus()`: `{map:{todo,grocery},lists,
//!   syncActive,people,…}`. It is CACHE-ONLY on the server (`todo_http.go:25-31`
//!   `case "/api/todo/status"` → `a.todoStatusPayload()`, "must not start a Graph request").
//! * `GET  /api/todo/lists/{id}/tasks` — `lists-core.js:170` `loadTasks` → `todo_http_tasks.go:17`
//!   `a.readTodoListCache(parts[3])`, i.e. `{listId, displayName, tasks:[…], lastError}`.
//! * `POST /api/todo/lists/{id}/tasks` body `{"title":…}` — `lists-actions.js:231` `addTask`;
//!   answered with the fresh CACHE (`todo_http_tasks.go:82-93` `a.json(w, cache)`).
//! * `POST /api/todo/lists/{id}/tasks/{taskId}` body = the patch (`{"title":…}`) — `lists-actions.js:214`
//!   `patchTask`'s NON-status path. A STATUS patch never takes this route: every checkbox tap is
//!   queued for 80 ms and leaves as `POST …/tasks/batch {"patches":[{"id","patch"},…]}`
//!   (`lists-core.js:156-199`), so the kiosk posts exactly the same bytes 1.5.26 does.
//! * `POST /api/todo/lists/{id}/tasks/{taskId}/delete` body `{}` — `lists-actions.js:250`.
//!
//! # Auth: these routes are PUBLIC in 1.5.26
//! `todo_http.go:45-60` builds the `manage` set — `/api/todo/lists`, `/dock`, `/map`, `/source`,
//! `/sync`, `/cadence`, `/migrate`, `/unlink`, the auth pair and the `sync-failures` write — and
//! only those require `X-Dashboard-Token`. The per-list task routes are NOT in it, so a task
//! write is an unauthenticated POST and the kiosk must NOT raise a PIN prompt for one. The tests
//! pin that: the stub server rejects any request that carries a token, and every task write still
//! succeeds.
//!
//! Every document is parsed into the smallest typed shape the native list paints (the same fields
//! `lists-actions.js`/`lists-people.js` read), and the raw JSON is kept so a status line or a
//! provider-only field is never lost.
use serde_json::{json, Value};

use super::http;

/// The same 256 KiB ceiling the S1 loader uses for a summary document; a per-list cache with 200
/// tasks is far below it.
const CAP: usize = 256 * 1024;

/// One household list (`todoListInfo`, `todo_types.go:32-37`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListInfo {
    pub id: String,
    pub display_name: String,
    /// `local` | `microsoft` (`todo_types.go:14-15`).
    pub origin: String,
}

impl ListInfo {
    /// `list.displayName || list.id` (`lists-core.js:36`).
    pub fn title(&self) -> &str {
        if self.display_name.is_empty() { &self.id } else { &self.display_name }
    }
}

/// One task (`todoTask`, `todo_types.go:69-80`) — only what the To Do panel paints.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// `notStarted` | `completed` | `inProgress` | `waitingOnOthers` (Graph vocabulary).
    pub status: String,
    pub importance: String,
    /// `dashgoAssignment.personNameSnapshot` — the local responsibility chip
    /// (`lists-people.js:16-23`). Empty when the task carries no assignment.
    pub person: String,
    /// `dashgoAssignment.personId` (`assignedID`, `lists-people.js:12`). Empty = Anyone.
    pub person_id: String,
}

impl Task {
    pub fn done(&self) -> bool { self.status == "completed" }
    /// `task.title || "Untitled task"` (`lists-actions.js:31`).
    pub fn label(&self) -> &str { if self.title.is_empty() { "Untitled task" } else { &self.title } }
}

/// A person the roster exposes (`lists-people.js:7`; `status.people`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub state: String,
}

/// One Quick add catalog entry (`todoGroceryMemoryItem`, `todo_grocery_memory.go:19-27`). It is
/// Dash-Go-local metadata: it never syncs, and `lists-grocery.js` is its only reader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroceryItem {
    pub key: String,
    pub title: String,
    pub uses: u32,
    pub pinned: bool,
    pub hidden: bool,
}

impl GroceryItem {
    /// `item.title||"Untitled item"` (`lists-grocery.js:119`).
    pub fn label(&self) -> &str { if self.title.is_empty() { "Untitled item" } else { &self.title } }
    /// `memoryUseText` (`lists-grocery.js:4-10`): `Pinned · Used 3 times`.
    pub fn use_text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.pinned {
            parts.push("Pinned".into());
        }
        parts.push(match self.uses {
            0 => "Ready to use".into(),
            1 => "Used once".into(),
            n => format!("Used {n} times"),
        });
        parts.join(" \u{b7} ")
    }
}

fn grocery_item_from(v: &Value) -> GroceryItem {
    GroceryItem {
        key: v.get("key").and_then(Value::as_str).unwrap_or("").to_string(),
        title: v.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        uses: v.get("uses").and_then(Value::as_u64).unwrap_or(0) as u32,
        pinned: v.get("pinned").and_then(Value::as_bool).unwrap_or(false),
        hidden: v.get("hidden").and_then(Value::as_bool).unwrap_or(false),
    }
}

/// `GET /api/todo/status` (`lists-core.js:52-58`).
#[derive(Debug, Clone, Default)]
pub struct TodoStatus {
    pub map_todo: String,
    pub map_grocery: String,
    pub lists: Vec<ListInfo>,
    pub people: Vec<Person>,
    /// `status.groceryMemory` (`lists-core.js:55`), the Quick add catalog.
    pub grocery_memory: Vec<GroceryItem>,
    pub sync_active: bool,
    pub raw: Value,
}

impl TodoStatus {
    pub fn from_json(v: &Value) -> TodoStatus {
        let map = v.get("map");
        let lists = v.get("lists").and_then(Value::as_array).map(|a| a.iter().map(list_from).collect()).unwrap_or_default();
        let people = v.get("people").and_then(Value::as_array).map(|a| a.iter().map(person_from).collect()).unwrap_or_default();
        let grocery_memory =
            v.get("groceryMemory").and_then(Value::as_array).map(|a| a.iter().map(grocery_item_from).collect()).unwrap_or_default();
        TodoStatus {
            map_todo: map.and_then(|m| m.get("todo")).and_then(Value::as_str).unwrap_or("").to_string(),
            map_grocery: map.and_then(|m| m.get("grocery")).and_then(Value::as_str).unwrap_or("").to_string(),
            lists,
            people,
            grocery_memory,
            sync_active: v.get("syncActive").and_then(Value::as_bool).unwrap_or(false),
            raw: v.clone(),
        }
    }

    /// `listIDForSlot`: the mapped id, but only when that list exists (`lists-core.js:12-15`).
    pub fn list_id_for(&self, slot: &str) -> Option<&str> {
        let want = if slot == "grocery" { &self.map_grocery } else { &self.map_todo };
        self.lists.iter().find(|l| &l.id == want && !want.is_empty()).map(|l| l.id.as_str())
    }

    pub fn list(&self, id: &str) -> Option<&ListInfo> { self.lists.iter().find(|l| l.id == id) }
    /// `listTitle` (`lists-core.js:35-38`).
    pub fn title(&self, id: &str) -> String { self.list(id).map(|l| l.title().to_string()).unwrap_or_else(|| id.to_string()) }
    pub fn active_people(&self) -> Vec<&Person> {
        self.people.iter().filter(|p| p.state == "active" && !p.id.is_empty() && !p.name.is_empty()).collect()
    }
}

fn list_from(v: &Value) -> ListInfo {
    ListInfo {
        id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        display_name: v.get("displayName").and_then(Value::as_str).unwrap_or("").to_string(),
        origin: v.get("origin").and_then(Value::as_str).unwrap_or("local").to_string(),
    }
}

fn person_from(v: &Value) -> Person {
    Person {
        id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        name: v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        state: v.get("state").and_then(Value::as_str).unwrap_or("").to_string(),
    }
}

/// `POST /api/todo/lists/clear-completed` (`todo_http.go:269-290`):
/// `{ok, cleared, cache, groceryMemory}`.
#[derive(Debug, Clone, Default)]
pub struct Cleared {
    pub cache: TaskCache,
    pub cleared: u32,
    pub memory: Vec<GroceryItem>,
}

impl Cleared {
    pub fn from_json(v: &Value) -> Cleared {
        Cleared {
            cache: TaskCache::from_json(v.get("cache").unwrap_or(&Value::Null)),
            cleared: v.get("cleared").and_then(Value::as_u64).unwrap_or(0) as u32,
            memory: memory_from(v),
        }
    }
}

/// `{groceryMemory:[…]}` — the answer to every `/api/todo/grocery-memory` action
/// (`todo_grocery_memory_http.go:53-54`).
fn memory_from(v: &Value) -> Vec<GroceryItem> {
    v.get("groceryMemory").and_then(Value::as_array).map(|a| a.iter().map(grocery_item_from).collect()).unwrap_or_default()
}

/// `todoListCache` (`todo_types.go:104-112`) — the answer to every task route.
#[derive(Debug, Clone, Default)]
pub struct TaskCache {
    pub list_id: String,
    pub display_name: String,
    pub tasks: Vec<Task>,
    /// `lastError` — the sync line reads "Offline cache · will retry Microsoft sync"
    /// (`lists-core.js:60`).
    pub last_error: String,
    pub raw: Value,
}

impl TaskCache {
    pub fn from_json(v: &Value) -> TaskCache {
        let tasks = v.get("tasks").and_then(Value::as_array).map(|a| a.iter().map(task_from).collect()).unwrap_or_default();
        TaskCache {
            list_id: v.get("listId").and_then(Value::as_str).unwrap_or("").to_string(),
            display_name: v.get("displayName").and_then(Value::as_str).unwrap_or("").to_string(),
            tasks,
            last_error: v.get("lastError").and_then(Value::as_str).unwrap_or("").to_string(),
            raw: v.clone(),
        }
    }
}

fn task_from(v: &Value) -> Task {
    Task {
        id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        title: v.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        status: v.get("status").and_then(Value::as_str).unwrap_or("notStarted").to_string(),
        importance: v.get("importance").and_then(Value::as_str).unwrap_or("normal").to_string(),
        person: v.get("dashgoAssignment").and_then(|a| a.get("personNameSnapshot")).and_then(Value::as_str).unwrap_or("").to_string(),
        person_id: v.get("dashgoAssignment").and_then(|a| a.get("personId")).and_then(Value::as_str).unwrap_or("").to_string(),
    }
}

/// One field patch. The JSON each variant serialises to is the 1.5.26 request body, verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Patch<'a> {
    /// `{status: "completed"}` / `{status:"notStarted"}` (`lists-actions.js:24`).
    Status(&'a str),
    /// `{title: …}` (`lists-actions.js:206`).
    Title(&'a str),
}

impl Patch<'_> {
    pub fn json(&self) -> Value {
        match self {
            Patch::Status(s) => json!({ "status": s }),
            Patch::Title(t) => json!({ "title": t }),
        }
    }
}

/// `POST …/tasks/batch`'s body, byte for byte (`lists-core.js:176-178`):
/// `{patches:[{id,patch},{id,patch}]}` in queue order. Built as text because `serde_json`'s `Map`
/// sorts its keys and the browser's body is in literal order.
pub fn batch_body(patches: &[(String, Patch<'_>)]) -> String {
    let items: Vec<String> =
        patches.iter().map(|(id, p)| super::json_body::obj(&[("id", json!(id)), ("patch", p.json())])).collect();
    format!("{{\"patches\":[{}]}}", items.join(","))
}

/// `encodeURIComponent` for one PATH SEGMENT. The list/task ids are `local-todo`/Graph GUIDs, so
/// this is only defensive; the server decodes `%xx` in the mux.
pub fn seg(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The one typed seam over the todo routes: the live loop uses [`HttpTodo`]; the tests use it
/// against a loopback stub server, so the exact bytes on the wire are what is asserted.
pub trait TodoBackend {
    fn status(&mut self) -> Result<TodoStatus, String>;
    fn tasks(&mut self, list: &str) -> Result<TaskCache, String>;
    fn add(&mut self, list: &str, title: &str) -> Result<TaskCache, String>;
    fn patch(&mut self, list: &str, task: &str, patch: Patch<'_>) -> Result<TaskCache, String>;
    /// `POST …/tasks/batch {patches:[{id,patch},…]}` (`lists-core.js:176-178`) — the 80 ms checkbox
    /// batch. A backend that does not serve it errors, which restores every queued row.
    fn batch(&mut self, _list: &str, _patches: &[(String, Patch<'_>)]) -> Result<TaskCache, String> {
        Err("todo batch: this backend does not serve /tasks/batch".into())
    }
    /// The control-server port this backend dials, when it has one — FX40's request lane builds its
    /// own client per request; a portless backend keeps the old blocking path (`HttpTodo` names one).
    fn port(&self) -> Option<u16> { None }
    fn delete(&mut self, list: &str, task: &str) -> Result<TaskCache, String>;
    /// `POST …/tasks/<id>/assignment {personId}` (`lists-people.js:96`) — the local household
    /// responsibility write. `person_id` empty is the `Anyone` choice.
    fn assign(&mut self, list: &str, task: &str, person_id: &str) -> Result<TaskCache, String>;
    /// `POST /api/todo/lists/clear-completed {listId, taskIds}` (`lists-actions.js:186`).
    fn clear_completed(&mut self, list: &str, ids: &[String]) -> Result<Cleared, String>;
    /// `POST /api/todo/grocery-memory <body>` (`lists-grocery.js:41`) — add/edit/pin/hide/
    /// restore/delete, answered with the whole catalog.
    fn memory(&mut self, body: Value) -> Result<Vec<GroceryItem>, String>;
}

/// The production backend: plain HTTP/1.1 to `127.0.0.1:<port>` (`data::http`, D27), no token —
/// see the module docs for why these routes are public.
#[derive(Debug, Clone, Copy)]
pub struct HttpTodo {
    pub port: u16,
}

impl HttpTodo {
    pub fn new(port: u16) -> HttpTodo { HttpTodo { port } }

    fn get(&self, path: &str) -> Result<Value, String> {
        let raw = http::get(self.port, path, CAP).map_err(|e| e.0)?;
        parse(&raw)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let bytes = serde_json::to_vec(body).map_err(|e| format!("encode {path}: {e}"))?;
        let raw = http::post_json(self.port, path, &bytes, CAP).map_err(|e| e.0)?;
        parse(&raw)
    }
}

fn parse(raw: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(raw).map_err(|e| format!("todo json: {e}"))
}

impl TodoBackend for HttpTodo {
    fn port(&self) -> Option<u16> { Some(self.port) }

    fn status(&mut self) -> Result<TodoStatus, String> {
        let v = self.get("/api/todo/status")?;
        if !v.is_object() {
            return Err("todo status: body is not an object".into());
        }
        Ok(TodoStatus::from_json(&v))
    }

    fn tasks(&mut self, list: &str) -> Result<TaskCache, String> {
        let v = self.get(&format!("/api/todo/lists/{}/tasks", seg(list)))?;
        if !v.is_object() {
            return Err("todo tasks: body is not an object".into());
        }
        Ok(TaskCache::from_json(&v))
    }

    fn add(&mut self, list: &str, title: &str) -> Result<TaskCache, String> {
        // `lists-actions.js:231` — `{title}` only, no status/importance.
        let v = self.post(&format!("/api/todo/lists/{}/tasks", seg(list)), &json!({ "title": title }))?;
        Ok(TaskCache::from_json(&v))
    }

    fn patch(&mut self, list: &str, task: &str, patch: Patch<'_>) -> Result<TaskCache, String> {
        // `lists-actions.js:213-215` — the patch IS the body.
        let v = self.post(&format!("/api/todo/lists/{}/tasks/{}", seg(list), seg(task)), &patch.json())?;
        Ok(TaskCache::from_json(&v))
    }

    fn delete(&mut self, list: &str, task: &str) -> Result<TaskCache, String> {
        // `lists-actions.js:252` — an explicit `{}` body, not an empty one.
        let v = self.post(&format!("/api/todo/lists/{}/tasks/{}/delete", seg(list), seg(task)), &json!({}))?;
        Ok(TaskCache::from_json(&v))
    }

    fn batch(&mut self, list: &str, patches: &[(String, Patch<'_>)]) -> Result<TaskCache, String> {
        // `lists-core.js:176-178` — ONE POST, every queued patch, in queue order.
        let path = format!("/api/todo/lists/{}/tasks/batch", seg(list));
        let out = http::post_json(self.port, &path, batch_body(patches).as_bytes(), CAP).map_err(|e| e.0)?;
        // `todo_http_tasks.go:78-87` answers `{ok, updated, cache}` — the CACHE is what the panel takes.
        let v = parse(&out)?;
        Ok(TaskCache::from_json(v.get("cache").unwrap_or(&Value::Null)))
    }

    fn assign(&mut self, list: &str, task: &str, person_id: &str) -> Result<TaskCache, String> {
        // `lists-people.js:96` — `{personId}`, and nothing else (`""` clears to Anyone).
        let v = self.post(&format!("/api/todo/lists/{}/tasks/{}/assignment", seg(list), seg(task)), &json!({ "personId": person_id }))?;
        Ok(TaskCache::from_json(&v))
    }

    fn clear_completed(&mut self, list: &str, ids: &[String]) -> Result<Cleared, String> {
        // `lists-actions.js:186` — `{listId, taskIds}`; `taskIds` is the SNAPSHOT taken before the
        // confirmation, so a row checked afterwards stays on the list.
        let body = json!({ "listId": list, "taskIds": ids });
        let v = self.post("/api/todo/lists/clear-completed", &body)?;
        Ok(Cleared::from_json(&v))
    }

    fn memory(&mut self, body: Value) -> Result<Vec<GroceryItem>, String> {
        let v = self.post("/api/todo/grocery-memory", &body)?;
        Ok(memory_from(&v))
    }
}
