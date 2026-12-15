//! `item` — one rotating-message record: the fields `eligibleMessage()` puts on a candidate
//! (`messages-core.js:41-57`) plus the selector fields the eligibility filter reads off a
//! `COMP_LIST` entry (`messages-schedule.js:153`): `when`, `date`, and the holiday flags
//! (`messages-holidays.js:44-51`). Identity/kind/category follow `messages-core.js:20-40`.

use serde_json::Value;

use super::jsval::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    Temporary,
    Scheduled,
    Birthday,
    Custom,
    Default,
    Feed,
}

impl MessageKind {
    /// The `kind` string 1.5.26 stores in history (`messages-core.js:20-28`).
    pub fn as_str(self) -> &'static str {
        match self {
            MessageKind::Temporary => "temporary",
            MessageKind::Scheduled => "scheduled",
            MessageKind::Birthday => "birthday",
            MessageKind::Custom => "custom",
            MessageKind::Default => "default",
            MessageKind::Feed => "feed",
        }
    }
}

/// A pool entry (raw `COMP_LIST` element) or an eligible candidate (`eligible_message`
/// output). Fields the JS source object does not carry stay at their defaults.
#[derive(Clone, Debug)]
pub struct MessageItem {
    pub text: String,
    /// `!!c.text` — `eligibleCompliments` skips entries whose text is falsy (:75).
    pub has_text: bool,
    pub weight: f64,
    /// `typeof c.share === "number"` only (:46).
    pub share: Option<f64>,
    pub kind: MessageKind,
    pub category: String,
    pub key: String,
    /// `defaultKey` (:52); history/fit consumers, not the picker.
    pub default_key: String,
    /// `c.id != null` (:50,36).
    pub has_id: bool,
    /// `String(c.id)`, only meaningful when `has_id`.
    pub id_text: String,
    pub source: String,
    pub origin: String,
    pub temporary: bool,
    pub scheduled: bool,
    pub bday: bool,
    pub priority: bool,
    pub holiday: bool,
    pub holiday_major: bool,
    /// `holidayEntryMatches` selectors (:44-51): `holidayOverlap === true/false`,
    /// `holidayLayers` / `holidayNames` already folded by `holidayTextKey`.
    pub holiday_overlap: Option<bool>,
    pub holiday_layers: Vec<String>,
    pub holiday_names: Vec<String>,
    /// `c.when.includes(bucket)` (:76). A non-array truthy `when` is unsupported.
    pub when: Option<Vec<String>>,
    /// `c.date !== md` (:77).
    pub date: Option<String>,
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn key_list(v: &Value, key: &str) -> Vec<String> {
    match v.get(key) {
        Some(Value::Array(items)) => {
            items.iter().map(holiday_text_key).filter(|s| !s.is_empty()).collect()
        }
        _ => Vec::new(),
    }
}

impl MessageItem {
    /// Mirror of a JSON pool object as 1.5.26 would see it (`messages-core.js:20-40`).
    pub fn from_value(v: &Value) -> MessageItem {
        let text_v = v.get("text").cloned().unwrap_or(Value::Null);
        let has_text = truthy(&text_v);
        let id_v = v.get("id");
        let source = if truthy(v.get("source").unwrap_or(&Value::Null)) {
            to_string(v.get("source").unwrap())
        } else {
            String::new()
        };
        let origin = str_field(v, "origin").unwrap_or("").to_string();
        let temporary = truthy(v.get("temporary").unwrap_or(&Value::Null));
        let scheduled = truthy(v.get("scheduled").unwrap_or(&Value::Null));
        let bday = truthy(v.get("_bday").unwrap_or(&Value::Null));
        let kind = kind_of(temporary, scheduled, bday, &origin, &source);
        let text = to_string(&text_v);
        let when = match v.get("when") {
            Some(Value::Array(items)) => {
                Some(items.iter().map(to_string).collect::<Vec<String>>())
            }
            Some(x) if truthy(x) => Some(vec![to_string(x)]),
            _ => None,
        };
        let date = match v.get("date") {
            Some(x) if truthy(x) => Some(to_string(x)),
            _ => None,
        };
        let mut out = MessageItem {
            has_text,
            weight: v.get("weight").map(to_number).unwrap_or(f64::NAN),
            share: v.get("share").and_then(|x| x.as_f64()),
            kind,
            category: String::new(),
            key: String::new(),
            default_key: String::new(),
            has_id: id_v.map(|x| !x.is_null()).unwrap_or(false),
            id_text: id_v.map(to_string).unwrap_or_default(),
            source,
            origin,
            temporary,
            scheduled,
            bday,
            priority: false,
            holiday: truthy(v.get("holiday").unwrap_or(&Value::Null)),
            holiday_major: truthy(v.get("holidayMajor").unwrap_or(&Value::Null)),
            holiday_overlap: v.get("holidayOverlap").and_then(|x| x.as_bool()),
            holiday_layers: key_list(v, "holidayLayers"),
            holiday_names: key_list(v, "holidayNames"),
            when,
            date,
            text,
        };
        out.category = category_of(&out);
        out.key = identity(&out, &out.text);
        out
    }

    /// `eligibleMessage(c, text, weight)` (`messages-core.js:41-57`): a fresh candidate
    /// object — the selector fields (`when`/`date`/holiday layers) are *not* copied.
    pub fn eligible_message(c: &MessageItem, text: String, weight: f64) -> MessageItem {
        let kind = c.kind;
        MessageItem {
            category: category_of(c),
            key: identity(c, &text),
            default_key: if kind == MessageKind::Default { norm_key(&text) } else { String::new() },
            priority: matches!(kind, MessageKind::Temporary | MessageKind::Scheduled | MessageKind::Birthday),
            text,
            has_text: true,
            weight: or_one(weight),
            share: c.share,
            kind,
            has_id: c.has_id,
            id_text: c.id_text.clone(),
            source: c.source.clone(),
            origin: c.origin.clone(),
            temporary: c.temporary,
            scheduled: c.scheduled,
            bday: c.bday,
            holiday: c.holiday,
            holiday_major: c.holiday_major,
            holiday_overlap: None,
            holiday_layers: Vec::new(),
            holiday_names: Vec::new(),
            when: None,
            date: None,
        }
    }

    /// UTF-16 length, the unit the readable-fallback sort compares.
    pub fn text_length(&self) -> usize {
        utf16_len(&self.text)
    }
}

fn kind_of(
    temporary: bool,
    scheduled: bool,
    bday: bool,
    origin: &str,
    source: &str,
) -> MessageKind {
    if temporary {
        MessageKind::Temporary
    } else if scheduled {
        MessageKind::Scheduled
    } else if bday {
        MessageKind::Birthday
    } else if origin == "custom" {
        MessageKind::Custom
    } else if origin == "default" {
        MessageKind::Default
    } else if !source.is_empty() {
        MessageKind::Feed
    } else {
        MessageKind::Default
    }
}

/// `messageKind` (`messages-core.js:20-28`).
pub fn message_kind(c: &MessageItem) -> MessageKind {
    kind_of(c.temporary, c.scheduled, c.bday, &c.origin, &c.source)
}

/// `messageCategory` (`messages-core.js:29-33`): feed items carry their lower-cased source.
fn category_of(c: &MessageItem) -> String {
    let kind = message_kind(c);
    if kind == MessageKind::Feed {
        let src = if c.source.is_empty() { "feed" } else { c.source.as_str() };
        format!("feed:{}", src.to_lowercase())
    } else {
        kind.as_str().to_string()
    }
}

/// `messageIdentity` (`messages-core.js:34-40`).
fn identity(c: &MessageItem, text: &str) -> String {
    let kind = message_kind(c);
    let norm = norm_key(text);
    if matches!(kind, MessageKind::Feed | MessageKind::Custom | MessageKind::Temporary | MessageKind::Scheduled)
        && c.has_id
    {
        return format!("{}:{}", kind.as_str(), c.id_text);
    }
    format!("{}:{}", kind.as_str(), norm)
}
