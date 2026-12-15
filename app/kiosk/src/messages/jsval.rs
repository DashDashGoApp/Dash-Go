//! `jsval` — the JS-coercion subset this port needs to agree with 1.5.26's message lane
//! (`app/ui/js`) on JSON payloads: `if (x)` truthiness, `String(x)`, `+x`, `x || d`,
//! `.trim().replace(/\s+/g, " ").toLowerCase()` and `String.length`.
//! Deliberately narrow: `serde_json::Value` in, `f64`/`String` out, no new dependencies.
//! Not covered (and never produced by these payloads): `+x` on hex/`Infinity` strings and
//! on arrays/objects, `String()` on objects, JS's full `trim()` set beyond `White_Space`.

use serde_json::Value;

/// `if (x)`: undefined/null/false/0/-0/NaN/"" are falsy; every array/object is truthy.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_none_or(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `+x`. Numeric strings follow `str::parse::<f64>`; anything else non-numeric is NaN.
pub fn to_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => if *b { 1.0 } else { 0.0 },
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = trim_js(s);
            if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
        }
        _ => f64::NAN,
    }
}

/// `String(x)` (`String` passes through, numbers use [`number_string`], containers are
/// unsupported here and read as `""`).
pub fn to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

/// `String(n)` for a JS number: integral values have no fraction, others use the shortest
/// round-trip form (same choice V8 makes for the doubles these payloads hold).
pub fn number_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == x.trunc() && x.abs() < 1e21 {
        let i = x as i64;
        if (i as f64) == x {
            return i.to_string();
        }
    }
    x.to_string()
}

/// `value || d` (`0`/`-0`/NaN are the falsy numbers; JSON has no undefined).
pub fn or(v: &Value, d: f64) -> f64 {
    let n = to_number(v);
    if n == 0.0 || n.is_nan() { d } else { n }
}

/// `weight || 1` on an already-computed weight (`messages-core.js:45`).
pub fn or_one(n: f64) -> f64 {
    if n == 0.0 || n.is_nan() { 1.0 } else { n }
}

/// JS `White_Space` + `LineTerminator` (plus the `\v` and `\u{feff}` that `/\s/` matches).
fn is_js_ws(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `String.prototype.trim()`.
pub fn trim_js(s: &str) -> &str {
    s.trim_start_matches(is_js_ws).trim_end_matches(is_js_ws)
}

/// `String.prototype.replace(/\s+/g, " ")` on already-trimmed text.
fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for c in s.chars() {
        if is_js_ws(c) {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(c);
            prev_ws = false;
        }
    }
    out
}

/// `messageNormKey` / `defaultMessageKey`
/// (`messages-core.js:19`, `messages-schedule.js:97-100`).
pub fn norm_key(text: &str) -> String {
    collapse_ws(trim_js(text)).to_lowercase()
}

/// `holidayTextKey` (`messages-holidays.js:10-12`): also folds ’‘ to `'` and –— to `-`.
pub fn holiday_text_key(v: &Value) -> String {
    let s = to_string(v);
    let s = collapse_ws(trim_js(&s.replace(['\u{2018}', '\u{2019}'], "'").replace(['\u{2013}', '\u{2014}'], "-")));
    s.to_lowercase()
}

/// `String.prototype.length` — UTF-16 code units, which is what the readable-fallback
/// length sort compares (`messages-schedule.js:194`).
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `Array.from(text).length` — the code-point count the recorder's readable stub compares.
pub fn code_points(s: &str) -> usize {
    s.chars().count()
}

/// `complimentCleanText` (`messages-fit.js:37`).
pub fn clean_text(raw: &str) -> String {
    collapse_ws(trim_js(raw))
}

/// `complimentDisplayText` (`messages-layout.js:5-8`): drop `\r`, keep the non-empty
/// cleaned lines, and if none survive clean the whole string.
pub fn display_text(raw: &str) -> String {
    let no_cr = raw.replace('\r', "");
    let lines: Vec<String> = no_cr
        .split('\n')
        .map(clean_text)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = lines.join("\n");
    if joined.is_empty() { clean_text(raw) } else { joined }
}

/// `text.replace(/^nsfw:\s*/i, "").trim()` (`messages-schedule.js:93`).
pub fn strip_nsfw_prefix(text: &str) -> String {
    let b = text.as_bytes();
    if b.len() >= 5 && b[0..4].eq_ignore_ascii_case(b"nsfw") && b[4] == b':' {
        return trim_js(text[5..].trim_start_matches(is_js_ws)).to_string();
    }
    text.to_string()
}

/// `.replace(/\s+/g, " ").toLowerCase()` on `String(x || "")`.
pub fn lower_trimmed(v: &Value) -> String {
    to_string(v).to_lowercase()
}
