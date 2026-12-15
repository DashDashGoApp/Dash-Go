//! T3-V2 — element identity join + geometry substitution (design doc §Q1, V2).
//!
//! A captured scene's items carry an optional `owner` key (normative definition in
//! `tools/capture/scene_dump.js`, mirrored by [`valid_key`]): the owner element's selector path
//! from `<html>` — `tag.class…#id[index]` segments joined by `>` — plus `~tN` for text runs
//! (N-th direct Text child) and `::before`/`::after` for pseudo boxes. This module rewrites a
//! captured scene's item positions from a table `{owner key -> rect}`; a rect is `[x, y, w, h]`
//! (old = the scene-recorded border-box `r` at that owner, walking its ancestor path) or
//! `{"old": [..], "new": [..]}` (explicit old — required for owners painting no rect item whose
//! delta is not exactly zero, e.g. text-only elements coming from V4's WebKit-fixture join).
//!
//! Substitution rules (screen-space coordinates; nesting composes because rects are absolute):
//! * an item moves via the FIRST hit on its owner-key chain `[own key, element path, parent …]`
//!   — a nested owner WITHOUT its own entry moves with its nearest moved ancestor; one WITH an
//!   entry is placed by its own absolute rect instead (children never double-move);
//! * `b` items hit at their OWN key take the new rect (`r := new`); every other moved item
//!   (inherited boxes, `t`/`v`/`s`/`i`/`c`) translates by the owner delta `d = new.origin −
//!   old.origin`: `r += d`, glyph boxes `g[i].(x,y) += d`, `ell += dx`;
//! * `clip` and all non-geometry fields are untouched (clip-follows-scroll-container is deferred;
//!   no captured scene needs it yet);
//! * items without an owner key, or whose chain misses the table, stay byte-identical;
//! * a table key no item chain reaches, a malformed key or rect, is an ERROR — silent no-ops
//!   would let a layout rename zero out the visual gate;
//! * byte-identity: an identity table reproduces the ORIGINAL file bytes — unchanged items are
//!   copied as their raw JSON text, never re-serialized; a box hit whose rect equals the old one
//!   counts as unchanged.
use std::collections::{HashMap, HashSet};
use serde_json::{Map, Value};

/// Errors are plain strings: every failure names the offending key/rect for the gate log.
pub type SubError = String;

/// One moved item: index in the items array (dump order), its owner key, and the table key that
/// moved it (its own key, or the ancestor entry it inherited from).
#[derive(Debug)]
pub struct Moved { pub index: usize, pub owner: String, pub via: String }
/// What a substitution did — `moved.len()` must equal the items whose bytes changed.
#[derive(Debug)]
pub struct Report { pub moved: Vec<Moved>, pub unchanged: usize, pub table_keys: usize }

// ---------------------------------------------------------------------------------------------
// owner-key grammar (mirror of scene_dump.js; see its header comment for the normative text)
// ---------------------------------------------------------------------------------------------

/// True iff `k` is a well-formed owner key. `~tN`/`::before`/`::after` suffixes are only legal on
/// the LAST segment. Class/id names exclude the structural characters `> ~ [ ] # . :`.
pub fn valid_key(k: &str) -> bool {
    if k.is_empty() { return false; }
    let mut segs = k.split('>').peekable();
    while let Some(seg) = segs.next() {
        let last = segs.peek().is_none();
        let mut c = seg.chars().peekable();
        // tag: [a-z][a-z0-9-]*
        match c.next() {
            Some(x) if x.is_ascii_lowercase() => {}
            _ => return false,
        }
        while matches!(c.peek(), Some(x) if x.is_ascii_lowercase() || x.is_ascii_digit() || *x == '-') { c.next(); }
        // (.class)* (#id)?
        loop {
            match c.peek() {
                Some('.') | Some('#') => {
                    let lead = c.next().unwrap();
                    let mut n = 0;
                    while let Some(&x) = c.peek() {
                        if !(x.is_ascii_alphanumeric() || x == '-' || x == '_') || x == lead { break; }
                        c.next(); n += 1;
                    }
                    if n == 0 { return false; }
                    if lead == '#' { break; } // at most one id
                }
                Some('[') => break,
                Some(':') | Some('~') if last => break,
                None => break,
                _ => return false,
            }
        }
        // [index]?
        if c.peek() == Some(&'[') {
            c.next();
            let mut n = 0;
            while matches!(c.peek(), Some(x) if x.is_ascii_digit()) { c.next(); n += 1; }
            if n == 0 || c.next() != Some(']') { return false; }
        }
        // suffix (last segment only)
        let rest: String = c.collect();
        if !last { if !rest.is_empty() { return false; } continue; }
        if rest.is_empty() { continue; }
        if rest != "::before" && rest != "::after"
            && (!rest.starts_with("~t") || rest.len() < 3 || !rest[2..].chars().all(|x| x.is_ascii_digit())) { return false; }
    }
    true
}

/// The owner-key chain an item resolves through: `[k, element path of k, parent, …, "html…"]`.
/// The `~tN` and pseudo suffixes are stripped for the element-path steps only.
fn chain(k: &str) -> Vec<&str> {
    let mut out = vec![k];
    let mut s = k;
    if let Some(i) = k.rfind("~t")
        && i > 0 && k[i + 2..].chars().all(|c| c.is_ascii_digit()) && !k[i + 2..].is_empty() {
            s = &k[..i];
            out.push(s);
        }
    for suf in ["::before", "::after"] {
        if let Some(stripped) = s.strip_suffix(suf) {
            s = stripped;
            out.push(s);
            break;
        }
    }
    while let Some(i) = s.rfind('>') {
        s = &s[..i];
        out.push(s);
    }
    out
}

/// The element path of an owner key (chain step that is a bare element path, i.e. chain[1] when a
/// suffix was stripped, chain[0] otherwise).
fn elem_of(k: &str) -> &str {
    let c = chain(k);
    if c.len() > 1 && (k.ends_with("::before") || k.ends_with("::after") || k.contains("~t")) { c[1] } else { c[0] }
}

// ---------------------------------------------------------------------------------------------
// table
// ---------------------------------------------------------------------------------------------

fn rect(v: &Value) -> Option<[f64; 4]> {
    let a = v.as_array()?;
    if a.len() != 4 { return None; }
    let r: Option<[f64; 4]> = a.iter().map(|n| n.as_f64()).collect::<Option<Vec<f64>>>().and_then(|v| <[f64; 4]>::try_from(v).ok());
    r
}
fn rect_val(r: [f64; 4]) -> Value { Value::Array(r.iter().map(|x| Value::from(*x)).collect()) }

struct Entry { old: Option<[f64; 4]>, new: [f64; 4] }

// ---------------------------------------------------------------------------------------------
// raw-splice JSON plumbing (the byte-identity guarantee)
// ---------------------------------------------------------------------------------------------

/// Byte span (exclusive end) of ONE JSON value starting at `start` (compact dumps only).
fn span_of_value(text: &str, start: usize) -> Option<usize> {
    let b = text.as_bytes();
    match b.get(start)? {
        b'{' | b'[' | b'"' => {
            let (mut i, mut depth, mut in_str, mut esc) = (start, 0i32, false, false);
            while i < b.len() {
                let c = b[i];
                if in_str {
                    if esc { esc = false; } else if c == b'\\' { esc = true; } else if c == b'"' { in_str = false; }
                } else {
                    match c {
                        b'"' => in_str = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => { depth -= 1; if depth == 0 { return Some(i + 1); } }
                        _ => {}
                    }
                }
                i += 1;
            }
            None
        }
        _ => {
            let mut i = start;
            while i < b.len() && !matches!(b[i], b',' | b']' | b'}' | b'\n' | b'\r') { i += 1; }
            while i > start && b[i - 1].is_ascii_whitespace() { i -= 1; }
            if i > start { Some(i) } else { None }
        }
    }
}

/// The top-level `"items"` array span (inclusive) plus every element's byte span (exclusive end)
/// — the raw slices the byte-identity guarantee is built from. Also exposed for the gate test, so
/// it can compare item bytes without re-serializing anything.
pub fn item_spans(text: &str) -> Option<((usize, usize), Vec<(usize, usize)>)> {
    let (s, e) = items_span(text)?;
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = s + 1;
    loop {
        while i < e && b[i].is_ascii_whitespace() { i += 1; }
        if i >= e { break; }
        let end = span_of_value(text, i)?;
        out.push((i, end));
        i = end;
        while i < e && b[i].is_ascii_whitespace() { i += 1; }
        if i < e && b[i] == b',' { i += 1; continue; }
        break;
    }
    Some(((s, e), out))
}

fn items_span(text: &str) -> Option<(usize, usize)> {
    let b = text.as_bytes();
    let (mut i, mut depth, mut in_str, mut esc) = (0usize, 0i32, false, false);
    while i < b.len() {
        let c = b[i];
        if in_str {
            if esc { esc = false; } else if c == b'\\' { esc = true; } else if c == b'"' { in_str = false; }
            i += 1;
            continue;
        }
        match c {
            b'"' => {
                // a key at object depth 1?
                if depth == 1 {
                    let end = text[i + 1..].find('"').map(|p| i + 1 + p)?;
                    if &text[i..end + 1] == "\"items\"" {
                        let mut j = end + 1;
                        while j < b.len() && (b[j].is_ascii_whitespace() || b[j] == b':') { j += 1; }
                        if b.get(j) != Some(&b'[') { return None; }
                        let (mut d, mut in_s, mut e2) = (0i32, false, false);
                        let mut k = j;
                        while k < b.len() {
                            let c = b[k];
                            if in_s {
                                if e2 { e2 = false; } else if c == b'\\' { e2 = true; } else if c == b'"' { in_s = false; }
                            } else if c == b'"' { in_s = true; }
                            else if c == b'[' { d += 1; }
                            else if c == b']' { d -= 1; if d == 0 { return Some((j, k)); } }
                            k += 1;
                        }
                        return None;
                    }
                    i = end + 1;
                    continue;
                }
                in_str = true;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------------------------
// substitution
// ---------------------------------------------------------------------------------------------

/// Per-scene lookups: captured border-box rects by element path (for delta `old`), plus the raw
/// item texts in array order.
struct SceneRaw<'a> {
    items: Vec<&'a str>,
    vals: Vec<Value>,
    rects: HashMap<String, [f64; 4]>,
}

fn scene_raw<'a>(text: &'a str, spans: &((usize, usize), Vec<(usize, usize)>)) -> Result<SceneRaw<'a>, SubError> {
    let raw: Vec<&'a str> = spans.1.iter().map(|(a, b)| &text[*a..*b]).collect();
    let mut vals = Vec::with_capacity(raw.len());
    for r in &raw { vals.push(serde_json::from_str::<Value>(r).map_err(|e| format!("item did not parse: {e}"))?); }
    let mut rects: HashMap<String, [f64; 4]> = HashMap::new();
    for v in &vals {
        let k = match v.get("owner").and_then(Value::as_str) { Some(k) => k, None => continue };
        let kind = v["k"].as_str().unwrap_or("");
        if !matches!(kind, "b" | "s" | "i" | "c" | "v") { continue; }
        // a pseudo box is not its host element's border box: never an anchor for the host
        let key = if k.ends_with("::before") || k.ends_with("::after") { k.to_string() } else { elem_of(k).to_string() };
        if let Some(r) = v.get("r").and_then(rect) { rects.entry(key).or_insert(r); }
    }
    Ok(SceneRaw { items: raw, vals, rects })
}

/// The captured `old` rect for table key `node`: the entry's explicit `old`, else the recorded
/// rect at `node`, else at its element path, else the first ANCESTOR element path with a recorded
/// rect, else (text runs targeted at their own element) the run's own glyph-box origin — a
/// self-anchor, exact for identity, only sound for delta-zero without an explicit `old`.
fn old_rect(sr: &SceneRaw, it: &Value, node: &str, explicit: Option<[f64; 4]>) -> Option<[f64; 4]> {
    if let Some(r) = explicit { return Some(r); }
    let c = chain(node);
    for n in &c[..c.len().max(1)] {
        if let Some(r) = sr.rects.get(*n) { return Some(*r); }
        let el = elem_of(n);
        if let Some(r) = sr.rects.get(el) { return Some(*r); }
    }
    if it["k"].as_str() == Some("t") && elem_of(node) == elem_of(it["owner"].as_str()?) {
        let gs = it["g"].as_array()?;
        let (mut x, mut y) = (f64::MAX, f64::MAX);
        for g in gs {
            let a = g.as_array()?;
            let (gx, gy) = (a[1].as_f64()?, a[2].as_f64()?);
            x = x.min(gx); y = y.min(gy);
        }
        Some([x, y, 0.0, 0.0])
    } else { None }
}

/// Substitute `scene_json`'s item geometry from `table` (`{owner key -> [x,y,w,h] | {old,new}}`).
/// Returns the new file text and a [`Report`]. See the module docs for the rules.
pub fn substitute(scene_json: &str, table: &Value) -> Result<(String, Report), SubError> {
    let spans = item_spans(scene_json).ok_or("no top-level \"items\" array found")?;
    let span = spans.0;
    let sr = scene_raw(scene_json, &spans)?;
    let tmap = table.as_object().ok_or("table must be a JSON object")?;
    let mut entries: Vec<(&str, Entry)> = Vec::with_capacity(tmap.len());
    for (k, v) in tmap {
        if !valid_key(k) { return Err(format!("table key is not a well-formed owner key: {k:?}")); }
        let e = if let Some(r) = rect(v) { Entry { old: None, new: r } }
            else if let Some(o) = v.as_object() {
                let new = o.get("new").and_then(rect).ok_or(format!("table[{k:?}] has no valid \"new\" rect"))?;
                let old = match o.get("old") { None => None, Some(v) => Some(rect(v).ok_or(format!("table[{k:?}] has an invalid \"old\" rect"))?) };
                Entry { old, new }
            } else { return Err(format!("table[{k:?}] is not a rect or {{old,new}}")); };
        entries.push((k.as_str(), e));
    }
    let tmap: HashMap<&str, &Entry> = entries.iter().map(|(k, e)| (*k, e)).collect();

    // every chain node of every owned item — anything in the table outside this set is an error
    let mut reachable: HashSet<&str> = HashSet::new();
    for v in &sr.vals {
        if let Some(k) = v.get("owner").and_then(Value::as_str) {
            if !valid_key(k) { return Err(format!("scene item owner key is malformed: {k:?}")); }
            for n in chain(k) { reachable.insert(n); }
        }
    }
    for (k, _) in &entries {
        if !reachable.contains(*k) {
            return Err(format!("table key {k:?} matches no scene item (stale/renamed owner — refusing to silently no-op)"));
        }
    }

    let mut rep = Report { moved: Vec::new(), unchanged: 0, table_keys: tmap.len() };
    let mut out: Vec<String> = Vec::with_capacity(sr.vals.len());
    for (idx, (raw, v)) in sr.items.iter().zip(&sr.vals).enumerate() {
        let owner = match v.get("owner").and_then(Value::as_str) { Some(k) => k, None => { out.push(raw.to_string()); rep.unchanged += 1; continue; } };
        let hit = chain(owner).into_iter().find(|n| tmap.contains_key(n));
        let (node, e) = match hit { Some(n) => (n, tmap[n]), None => { out.push(raw.to_string()); rep.unchanged += 1; continue; } };
        let old = match old_rect(&sr, v, node, e.old) {
            Some(r) => r,
            None => return Err(format!("no captured anchor for table key {node:?} (owner {owner:?}): give the entry an explicit \"old\" rect")),
        };
        let (dx, dy) = (e.new[0] - old[0], e.new[1] - old[1]);
        let mut v2 = v.clone();
        let own_box = v2["k"].as_str() == Some("b") && node == owner;
        let changed;
        if own_box {
            changed = rect(v2.get("r").unwrap_or(&Value::Null)) != Some(e.new);
            if changed { v2["r"] = rect_val(e.new); }
        } else {
            changed = dx != 0.0 || dy != 0.0;
            if changed {
                if let Some(r) = rect(v2.get("r").unwrap_or(&Value::Null)) { v2["r"] = rect_val([r[0] + dx, r[1] + dy, r[2], r[3]]); }
                if let Some(gs) = v2.get("g").and_then(Value::as_array).cloned() {
                    let gs: Vec<Value> = gs.iter().map(|g| {
                        let mut a = g.as_array().unwrap().clone();
                        a[1] = Value::from(a[1].as_f64().unwrap() + dx);
                        a[2] = Value::from(a[2].as_f64().unwrap() + dy);
                        Value::Array(a)
                    }).collect();
                    v2["g"] = Value::Array(gs);
                }
                if let Some(el) = v2.get("ell").and_then(Value::as_array).cloned() {
                    let el: Vec<Value> = el.iter().enumerate().map(|(i, x)| if i == 0 { Value::from(x.as_f64().unwrap() + dx) } else { x.clone() }).collect();
                    v2["ell"] = Value::Array(el);
                }
            }
        }
        if changed {
            rep.moved.push(Moved { index: idx, owner: owner.to_string(), via: node.to_string() });
            out.push(serde_json::to_string(&v2).map_err(|e| format!("re-serialize failed: {e}"))?);
        } else { out.push(raw.to_string()); rep.unchanged += 1; }
    }
    let items = format!("[{}]", out.join(","));
    Ok((format!("{}{}{}", &scene_json[..span.0], items, &scene_json[span.1 + 1..]), rep))
}

/// The identity table for a captured scene: every distinct owner key -> `{old: A, new: A}` with A
/// its captured anchor rect (see [`substitute`]). Feeding it back must reproduce the scene bytes.
pub fn identity_table(scene_json: &str) -> Result<Value, SubError> {
    let spans = item_spans(scene_json).ok_or("no top-level \"items\" array found")?;
    let sr = scene_raw(scene_json, &spans)?;
    let mut map = Map::new();
    for v in &sr.vals {
        let k = match v.get("owner").and_then(Value::as_str) { Some(k) => k, None => continue };
        if map.contains_key(k) { continue; }
        let a = match old_rect(&sr, v, elem_of(k), None) {
            Some(a) => a,
            None => return Err(format!("owner {k:?} has no captured anchor for the identity table")),
        };
        let mut e = Map::new();
        e.insert("old".into(), rect_val(a));
        e.insert("new".into(), rect_val(a));
        map.insert(k.to_string(), Value::Object(e));
    }
    Ok(Value::Object(map))
}
