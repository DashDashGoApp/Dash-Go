//! `state` — the picker's persisted memory: the recent-history window and the per-category
//! "fewer messages like this" weights, in the exact JSON shape 1.5.26 keeps in
//! `localStorage` (`app/ui/js/messages-core.js:131-207`) so a later chunk can migrate an
//! existing kiosk's store instead of resetting its rotation.

use serde_json::Value;

use super::item::MessageItem;
use super::jsval::*;

/// `MESSAGE_ROTATION_STORE` (`messages-core.js:131`).
pub const MESSAGE_ROTATION_STORE: &str = "dashboard:messageRotation:v1";
/// `MESSAGE_CATEGORY_PREF_STORE` (`messages-core.js:132`).
pub const MESSAGE_CATEGORY_PREF_STORE: &str = "dashboard:messageCategoryPrefs:v1";
/// `MESSAGE_RECENT_LIMIT` (`messages-core.js:133`).
pub const MESSAGE_RECENT_LIMIT: usize = 50;
/// `MESSAGE_EXACT_COOLDOWN` (`messages-core.js:134`): the window of keys the candidate
/// filter tries to avoid — a preference, not a ban (see `pick::fair_message_candidates`).
pub const MESSAGE_EXACT_COOLDOWN: usize = 24;
/// `showFewerMessagesLike`'s step and floor (`messages-core.js:199`).
pub const LESS_STEP: f64 = 0.65;
pub const LESS_MIN: f64 = 0.25;
/// `COMP_UNREADABLE_LIMIT` (`messages-fit.js:19-29`): FIFO cap on remembered drops.
pub const UNREADABLE_LIMIT: usize = 200;

/// One entry of `history.recent` — the only history payload the lane reads (:213,218,231).
#[derive(Clone, Debug, PartialEq)]
pub struct RecentEntry {
    pub key: String,
    pub category: String,
    pub kind: String,
    pub ts: f64,
}

/// Session state the rotate step threads through: history, prefs, the previous pick
/// (`_lastCompItem`), and the remembered-unreadable set (`COMP_UNREADABLE`).
#[derive(Clone, Debug, Default)]
pub struct RotationState {
    recent: Vec<RecentEntry>,
    /// Insertion order preserved, like the JS object's key order.
    less: Vec<(String, f64)>,
    pub last_key: Option<String>,
    /// Geometry-revision-independent drop memory; the JS keys are
    /// `compUnreadableRevision() + "|" + key` (`messages-fit.js:26-31`).
    pub unreadable: Vec<String>,
}

/// `normalizeMessageHistory` (`messages-core.js:143-147`).
fn normalize_recent(h: &Value) -> Vec<RecentEntry> {
    let arr = match h.get("recent") {
        Some(Value::Array(a)) => a,
        _ => return Vec::new(),
    };
    let mut out: Vec<RecentEntry> = Vec::new();
    for x in arr {
        if x.is_null() || !x.is_object() {
            continue;
        }
        let key = x.get("key").map(to_string).unwrap_or_default();
        let cat = x.get("category").map(to_string).unwrap_or_default();
        if key.is_empty() || cat.is_empty() {
            continue; // `filter(x => x && x.key && x.category)`
        }
        out.push(RecentEntry {
            kind: x.get("kind").map(to_string).unwrap_or_default(),
            ts: x.get("ts").map(to_number).unwrap_or(f64::NAN),
            key,
            category: cat,
        });
    }
    let n = out.len();
    if n > MESSAGE_RECENT_LIMIT {
        out.drain(0..n - MESSAGE_RECENT_LIMIT);
    }
    out
}

/// `normalizeMessagePrefs` (`messages-core.js:148-152`).
fn normalize_less(p: &Value) -> Vec<(String, f64)> {
    match p.get("less") {
        Some(Value::Object(m)) => m
            .iter()
            .map(|(k, v)| (k.clone(), to_number(v)))
            .collect(),
        _ => Vec::new(),
    }
}

impl RotationState {
    /// Load from the two stored documents (already parsed; `_safeJsonLoad` on a bad
    /// document yields the fallback `{recent:[]}` / `{less:{}}`).
    pub fn load(rotation: &Value, prefs: &Value) -> RotationState {
        RotationState {
            recent: normalize_recent(rotation),
            less: normalize_less(prefs),
            last_key: None,
            unreadable: Vec::new(),
        }
    }

    /// Empty state, as a first boot sees it.
    pub fn empty() -> RotationState {
        RotationState::load(&Value::Null, &Value::Null)
    }

    pub fn recent(&self) -> &[RecentEntry] {
        &self.recent
    }

    pub fn less(&self) -> &[(String, f64)] {
        &self.less
    }

    /// `prefs.less[category]`, as the weight function reads it (:241).
    pub fn less_for(&self, category: &str) -> Option<f64> {
        self.less.iter().find(|(k, _)| k == category).map(|(_, v)| *v)
    }

    /// `recordMessagePick` + `saveMessageRotationHistory` (messages-core.js:202-207,170-173):
    /// push `{key, category, kind, ts}` then re-normalise (drop empties, cap at the limit).
    pub fn record_pick(&mut self, item: &MessageItem, ts_ms: f64) {
        self.recent.push(RecentEntry {
            key: item.key.clone(),
            category: item.category.clone(),
            kind: item.kind.as_str().to_string(),
            ts: ts_ms,
        });
        let n = self.recent.len();
        if n > MESSAGE_RECENT_LIMIT {
            self.recent.drain(0..n - MESSAGE_RECENT_LIMIT);
        }
    }

    /// `showFewerMessagesLike` (`messages-core.js:195-201`).
    pub fn show_fewer_messages_like(&mut self, category: &str) {
        if category.is_empty() {
            return;
        }
        let cur = match self.less_for(category) {
            Some(v) if v.is_finite() => v,
            _ => 1.0,
        };
        let next = LESS_MIN.max(1.0f64.min(cur * LESS_STEP));
        match self.less.iter_mut().find(|(k, _)| k == category) {
            Some(slot) => slot.1 = next,
            None => self.less.push((category.to_string(), next)),
        }
    }

    /// `compUnreadableAdd` (`messages-fit.js:26-29`), FIFO-capped like the JS `Set`.
    pub fn mark_unreadable(&mut self, key: &str) {
        if self.unreadable.iter().any(|k| k == key) {
            return;
        }
        self.unreadable.push(key.to_string());
        while self.unreadable.len() > UNREADABLE_LIMIT {
            self.unreadable.remove(0);
        }
    }

    pub fn is_unreadable(&self, key: &str) -> bool {
        self.unreadable.iter().any(|k| k == key)
    }

    /// `JSON.stringify(messageRotationHistory())`, field order included, so the store a
    /// 1.5.26 kiosk wrote is byte-for-byte what this writes (`messages-core.js:205`).
    pub fn to_rotation_json(&self) -> String {
        let mut s = String::from("{\"recent\":[");
        for (i, e) in self.recent.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"key\":");
            push_json_str(&mut s, &e.key);
            s.push_str(",\"category\":");
            push_json_str(&mut s, &e.category);
            s.push_str(",\"kind\":");
            push_json_str(&mut s, &e.kind);
            s.push_str(",\"ts\":");
            s.push_str(&number_string(e.ts));
            s.push('}');
        }
        s.push_str("]}");
        s
    }

    /// `JSON.stringify(messageCategoryPrefs())`.
    pub fn to_prefs_json(&self) -> String {
        let mut s = String::from("{\"less\":{");
        for (i, (k, v)) in self.less.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            push_json_str(&mut s, k);
            s.push(':');
            s.push_str(&number_string(*v));
        }
        s.push_str("}}");
        s
    }
}

/// `JSON.stringify` string escaping for the store documents (control chars escaped,
/// everything else emitted as UTF-8).
fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
