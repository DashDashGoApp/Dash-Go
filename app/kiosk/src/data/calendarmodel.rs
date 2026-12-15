//! F22g — the Calendar Manager MODEL: the `/api/calendars/manage` document, its rows, the private
//! connection twins and the JS's own label/presentation rules (`control-calendars.js:119-208`,
//! `control-private-calendars.js:44-66`). Split out of `calendars_api` for the 400-line guard and
//! re-exported there, so every caller keeps the `calendars_api::Manage` path.
use serde_json::Value;

/// One Calendar Manager row, already ENRICHED with its private-calendar twin
/// (`ctrlCalendarManagerEnrichRows`, `control-calendars.js:139-156`: matched by `row.url ==
/// selected.source`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub url: String,
    pub enabled: bool,
    /// `outputEnabled` — `undefined` is not `false`, so a missing key keeps output ON
    /// (`item.enabled!==false&&item.outputEnabled!==false`, `:166`).
    pub output_enabled: bool,
    pub kind: String,
    pub color: String,
    pub owner: String,
    pub source_label: String,
    pub private_selected: bool,
    pub private_writable: bool,
    pub private_sync: String,
    pub private_state: String,
    pub provider: String,
    pub delete_allowed: bool,
    pub pair: String,
    pub remote_id: String,
}

impl Row {
    /// `ctrlCalendarManagerStatusLabel` (`:176-180`).
    pub fn status_label(&self) -> &'static str {
        if self.kind == "app" && !self.output_enabled {
            return "Output off";
        }
        if self.enabled {
            "Shown"
        } else {
            "Hidden"
        }
    }

    /// `ctrlCalendarManagerSourceLabel` (`:181-190`), `.replace(/ · .*/,"")` included.
    pub fn source_label(&self) -> String {
        if self.private_selected {
            return if self.provider == "google" { "Google".into() } else { "iCloud / CalDAV".into() };
        }
        if self.kind == "symlink" {
            return "Calendar link".into();
        }
        if self.kind == "app" {
            return "Dash-Go app".into();
        }
        let raw = if self.source_label.is_empty() { "Local calendar" } else { &self.source_label };
        match raw.find(" \u{00b7} ") {
            Some(i) => raw[..i].to_string(),
            None => raw.to_string(),
        }
    }

    /// `ctrlCalendarManagerAccessLabel` (`:191-194`).
    pub fn access_label(&self) -> &'static str {
        if self.private_selected {
            return if self.private_writable { "Two-way" } else { "View-only" };
        }
        "Local"
    }

    /// `ctrlCalendarManagerHealthLabel` (`:195-201`).
    pub fn health_label(&self) -> &'static str {
        let state = if self.private_sync.is_empty() { self.private_state.as_str() } else { self.private_sync.as_str() };
        match state {
            "conflict" => "Conflict",
            "attention-auth" | "attention-undiscovered" | "attention-empty" | "failed" => "Needs attention",
            _ => "Healthy",
        }
    }

    /// `ctrlCalendarManagerDetail` (`:202-208`).
    pub fn detail(&self) -> String {
        let mut bits = vec![self.source_label(), self.access_label().to_string()];
        if self.kind == "symlink" {
            bits.push("external target preserved".into());
        }
        if !self.enabled && self.output_enabled {
            bits.push("hidden from dashboard".into());
        }
        bits.join(" \u{00b7} ")
    }

    /// `ctrlCalendarManagerSummary` (`:164-174`): `N calendars · N shown on dashboard · N two-way
    /// synced[ · N needs attention]`.
    pub fn summary(rows: &[Row]) -> String {
        let shown = rows.iter().filter(|r| r.enabled && r.output_enabled).count();
        let two_way = rows.iter().filter(|r| r.private_selected && r.private_writable).count();
        let attention = rows.iter().filter(|r| r.health_label() != "Healthy").count();
        let mut bits = vec![
            format!("{} calendar{}", rows.len(), if rows.len() == 1 { "" } else { "s" }),
            format!("{shown} shown on dashboard"),
            format!("{two_way} two-way synced"),
        ];
        if attention > 0 {
            bits.push(format!("{attention} needs attention"));
        }
        bits.join(" \u{00b7} ")
    }

    /// The rows `renderCtrlCalendarManagerData` puts in the LOCAL list
    /// (`item.privateSelected!==true&&item.kind!=="writeback"`, `:264`).
    pub fn is_local(&self) -> bool {
        !self.private_selected && self.kind != "writeback"
    }
}

/// One `privateCalendars.selected` / `.candidates` entry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrivateRow {
    pub source: String,
    pub name: String,
    pub color: String,
    pub provider: String,
    pub provider_label: String,
    pub writable: bool,
    pub sync: String,
    pub state: String,
    pub pair: String,
    pub remote_id: String,
    pub delete_allowed: bool,
    pub selected: bool,
}

impl PrivateRow {
    /// `ctrlPrivateCalendarProvider` (`control-private-calendars.js:44`).
    pub fn provider_label(&self) -> String {
        if self.provider_label.is_empty() {
            if self.provider == "google" { "Google".into() } else { "iCloud / CalDAV".into() }
        } else {
            self.provider_label.clone()
        }
    }

    /// `ctrlPrivateCalendarPresentation` (`:53-66`) → `(kind, label, detail)`.
    pub fn presentation(&self, wb_enabled: bool, registered: bool, registered_enabled: bool) -> (&'static str, &'static str, String) {
        let p = self.provider_label();
        let sync = self.sync.as_str();
        if sync == "conflict" || self.state == "conflict" {
            return ("conflict", "Conflict", format!("{p} \u{00b7} Sync conflict \u{2014} choose a version"));
        }
        if sync == "attention-undiscovered" {
            return ("attention", "Needs attention", format!("{p} \u{00b7} Connection repair required"));
        }
        if sync == "attention-auth" || sync == "skipped" {
            return ("attention", "Authorization required", format!("{p} \u{00b7} Authorization required"));
        }
        if sync == "attention-empty" {
            return ("attention", "Needs attention", format!("{p} \u{00b7} Local sync safety check required"));
        }
        if sync == "failed" {
            return ("attention", "Needs attention", format!("{p} \u{00b7} Last sync failed"));
        }
        if !self.writable {
            return ("readonly", "View-only", format!("{p} \u{00b7} Dash-Go cannot change it"));
        }
        if !registered {
            return ("attention", "Needs attention", format!("{p} \u{00b7} Writeback registration required"));
        }
        if !wb_enabled {
            return ("readonly", "Edits off", format!("{p} \u{00b7} Dashboard edits off"));
        }
        if !registered_enabled {
            return ("readonly", "Edits off", format!("{p} \u{00b7} Dashboard edits disabled"));
        }
        ("healthy", "Two-way", format!("{p} \u{00b7} Dash-Go can send approved changes"))
    }

    /// `ctrlCalendarManagerHealthLabel`'s attention set over the row's own `sync`/`state`
    /// (`control-calendars.js:195-201`): `conflict` and the four `attention-*` names.
    pub fn health_attention(&self) -> bool {
        let st = if self.sync.is_empty() { self.state.as_str() } else { self.sync.as_str() };
        matches!(st, "conflict" | "attention-auth" | "attention-undiscovered" | "attention-empty" | "failed")
    }

    /// `ctrlPrivateCalendarAuthHelp` (`:50-52`): the note row, empty when it does not apply.
    pub fn auth_help(&self) -> &'static str {
        let sync = self.sync.as_str();
        if sync != "attention-auth" && sync != "skipped" {
            return "";
        }
        if self.provider == "google" {
            "Google authorization is required. Reconnect this account through private-calendar setup from SSH, then return here and use Sync now."
        } else {
            "The calendar server rejected authentication. Update the account or app password through private-calendar setup from SSH, then return here and use Sync now."
        }
    }
}

/// `privateCalendars` (`ctrlPrivateCalendarSettings`, `:4-8`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrivateState {
    pub available: bool,
    pub discovering: bool,
    pub candidates: Vec<PrivateRow>,
    pub selected: Vec<PrivateRow>,
    pub notices: Vec<String>,
    pub legacy_broad_mirror: bool,
}

/// `GET /api/calendar/writeback/status`, folded into `/api/calendars/manage`'s `writeback`
/// (`ctrlCalendarWritebackSettings(status)`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Writeback {
    pub enabled: bool,
    pub require_pin: bool,
    pub calendars: Vec<(String, bool)>,
    pub last_detail: String,
}

impl Writeback {
    /// The registration flag for `source`, matched by [`super::calsource::same_source`] — the
    /// registration document and the private row spell the same calendar's source differently.
    pub fn registered(&self, source: &str) -> Option<bool> {
        self.calendars.iter().find(|(s, _)| super::calsource::same_source(s, source)).map(|(_, e)| *e)
    }
}

/// One `trash[]` entry (`ctrlCalendarTrashRow`, `:250-259`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrashRow {
    pub id: String,
    pub name: String,
    pub is_symlink: bool,
    pub purge_after: String,
}

impl TrashRow {
    /// `${isSymlink?"Calendar link":"Local calendar"} · restores until ${purgeAfter.slice(0,10)}`.
    pub fn sub(&self) -> String {
        let kind = if self.is_symlink { "Calendar link" } else { "Local calendar" };
        let day: String = self.purge_after.chars().take(10).collect();
        format!("{kind} \u{00b7} restores until {day}")
    }
}

/// The whole `GET /api/calendars/manage` document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manage {
    pub rows: Vec<Row>,
    pub private: PrivateState,
    pub writeback: Writeback,
    pub trash: Vec<TrashRow>,
    pub retention_days: i64,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// JS truthiness for a JSON value (`undefined`/`null`/`false`/`0`/`""` are falsy).
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(t)) => !t.is_empty(),
        Some(_) => true,
    }
}

impl Manage {
    pub fn from_value(v: &Value) -> Manage {
        let selected = private_rows(v.pointer("/privateCalendars/selected"));
        let calendars = v.get("calendars").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut rows = Vec::new();
        for c in calendars.iter() {
            let url = s(c, "url");
            // FX16: the server lowercases `url` (`SourceIdentity`) but not `selected[].source`, so an
            // exact match dropped the private twin of every calendar whose name has a capital.
            let twin = selected.iter().find(|r| super::calsource::same_source(&r.source, &url));
            let mut row = Row {
                name: s(c, "name"),
                url: url.clone(),
                enabled: c.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                output_enabled: c.get("outputEnabled").and_then(Value::as_bool).unwrap_or(true),
                kind: s(c, "kind"),
                color: s(c, "color"),
                owner: s(c, "owner"),
                source_label: s(c, "sourceLabel"),
                ..Row::default()
            };
            if let Some(t) = twin {
                row.private_selected = true;
                row.private_writable = t.writable;
                row.private_sync = t.sync.clone();
                row.private_state = t.state.clone();
                row.provider = t.provider.clone();
                if !t.provider_label.is_empty() {
                    row.source_label = t.provider_label.clone();
                }
                row.delete_allowed = t.delete_allowed;
                row.pair = t.pair.clone();
                row.remote_id = t.remote_id.clone();
            }
            rows.push(row);
        }
        let wb = v.get("writeback").cloned().unwrap_or(Value::Null);
        let writeback = Writeback {
            enabled: wb.get("enabled").and_then(Value::as_bool).unwrap_or(false),
            require_pin: wb.get("requirePin").and_then(Value::as_bool).unwrap_or(false),
            calendars: wb
                .get("calendars")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|c| (s(c, "source"), c.get("enabled").and_then(Value::as_bool).unwrap_or(true))).collect())
                .unwrap_or_default(),
            last_detail: s(wb.get("last").unwrap_or(&Value::Null), "detail"),
        };
        let trash = v
            .get("trash")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|t| TrashRow {
                        id: s(t, "id"),
                        name: s(t, "name"),
                        is_symlink: t.get("isSymlink").and_then(Value::as_bool).unwrap_or(false),
                        purge_after: s(t, "purgeAfter"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let pv = v.get("privateCalendars").cloned().unwrap_or(Value::Null);
        let private = PrivateState {
            available: pv.get("available").and_then(Value::as_bool).unwrap_or(false),
            discovering: pv.get("discovering").and_then(Value::as_bool).unwrap_or(false),
            candidates: private_rows(pv.get("candidates")),
            selected,
            notices: pv.get("notices").and_then(Value::as_array).map(|a| a.iter().map(|n| n.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
            legacy_broad_mirror: pv.get("legacyBroadMirror").and_then(Value::as_bool).unwrap_or(false),
        };
        Manage {
            rows,
            private,
            writeback,
            trash,
            retention_days: v.get("retentionDays").and_then(Value::as_i64).unwrap_or(30),
        }
    }
}

fn private_rows(v: Option<&Value>) -> Vec<PrivateRow> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|r| PrivateRow {
                    source: s(r, "source"),
                    name: s(r, "name"),
                    color: s(r, "color"),
                    provider: s(r, "provider"),
                    provider_label: s(r, "providerLabel"),
                    writable: r.get("writable").and_then(Value::as_bool).unwrap_or(false),
                    sync: s(r, "sync"),
                    state: s(r, "state"),
                    pair: s(r, "pair"),
                    remote_id: s(r, "remoteId"),
                    delete_allowed: r.get("deleteAllowed").and_then(Value::as_bool).unwrap_or(false),
                    selected: r.get("selected").and_then(Value::as_bool).unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}
