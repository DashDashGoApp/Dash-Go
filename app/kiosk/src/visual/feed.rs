//! T3-V4 — the layout FEED driver (design doc §Q1 V4): run the `src/layout/**` modules on the
//! exact T3-V3 scene payloads and emit, per scene, an element-rect table in the V2 owner-key
//! format — the input of [`super::substitute`].
//!
//! Rules (V2, visual-gate reference):
//! * element-level keys only — text runs inherit through the owner chain;
//! * an owner that paints a rect item gets the bare `[x,y,w,h]` entry (old = the scene anchor);
//! * an owner that paints NO rect item gets `{"old": webkit-rect, "new": rust-rect}` where the
//!   WebKit rect comes from the surface's box-fixture join (the same `(block,row,slot)`-style
//!   join the surface's box gate uses) — only after the feed PROVES the fixture and the scene
//!   agree on every painted box of that group;
//! * elements Rust has no layout box for (chrome, icons, clock digits, OSK keys, …) are left
//!   OUT of the table — they stay at their WebKit positions; each surface lists them.
//!
//! Page placement uses scene-recorded structural anchors (the painted rect of the scroll
//! container / column / panel the subtree lives in): the gate ratios are about the layout
//! model's own relative geometry, and a captured ancestor is the same seam the renderer gets.
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

pub type Rect = [f64; 4];

/// One table entry: the scene owner key, the element class (gate-report grouping), the explicit
/// WebKit `old` when the owner paints no rect item, and the Rust `new` rect.
#[derive(Debug, Clone)]
pub struct FeedBox {
    pub owner: String,
    pub class: &'static str,
    pub old: Option<Rect>,
    pub new: Rect,
}

/// The feed result for one surface of one scene.
pub struct SurfaceFeed {
    pub surface: &'static str,
    pub boxes: Vec<FeedBox>,
    /// (element class, reason) — left OUT of the table, stays at the WebKit position.
    pub left_out: Vec<(&'static str, &'static str)>,
}

impl SurfaceFeed {
    /// The substitute() table for this surface.
    pub fn table(&self) -> Value {
        let mut m = Map::new();
        for b in &self.boxes {
            let v = match b.old {
                Some(o) => {
                    let mut e = Map::new();
                    e.insert("old".into(), Value::Array(o.iter().map(|x| Value::from(*x)).collect()));
                    e.insert("new".into(), Value::Array(b.new.iter().map(|x| Value::from(*x)).collect()));
                    Value::Object(e)
                }
                None => Value::Array(b.new.iter().map(|x| Value::from(*x)).collect()),
            };
            m.insert(b.owner.clone(), v);
        }
        Value::Object(m)
    }
}

// ---------------------------------------------------------------------------------------------
// scene index (owner-keyed)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Seg {
    pub tag: String,
    pub cls: Vec<String>,
    pub id: Option<String>,
    pub idx: usize,
}

pub fn parse_seg(s: &str) -> Seg {
    let (head, idx) = match (s.find('['), s.ends_with(']')) {
        (Some(i), true) => (&s[..i], s[i + 1..s.len() - 1].parse().unwrap_or(usize::MAX)),
        _ => (s, usize::MAX),
    };
    let mut tag = String::new();
    let mut cls = Vec::new();
    let mut id: Option<String> = None;
    let mut cur = String::new();
    let mut tok = 0usize; // number of separators seen
    let mut pending = '.'; // the separator that opened `cur`
    for ch in head.chars() {
        if ch == '.' || ch == '#' {
            if tok == 0 {
                tag = std::mem::take(&mut cur);
            } else if pending == '#' {
                id = Some(std::mem::take(&mut cur));
            } else if !cur.is_empty() {
                cls.push(std::mem::take(&mut cur));
            }
            pending = ch;
            tok += 1;
        } else {
            cur.push(ch);
        }
    }
    if tok == 0 {
        tag = cur;
    } else if pending == '#' {
        id = Some(cur);
    } else if !cur.is_empty() {
        cls.push(cur);
    }
    Seg { tag, cls, id, idx }
}

pub fn seg_match(s: &Seg, tag: &str, cls: &[&str], id: Option<&str>) -> bool {
    s.tag == tag
        && cls.iter().all(|c| s.cls.iter().any(|x| x == c))
        && match (id, &s.id) {
            (Some(w), Some(h)) => w == h,
            (None, _) => true,
            (Some(_), None) => false,
        }
}

pub struct Scene {
    pub text: String,
    pub v: Value,
    paths: HashSet<String>,
    order: Vec<String>,
    rects: HashMap<String, Rect>,
}

fn elem_of_owner(o: &str) -> &str {
    let mut s = o;
    if let Some(i) = s.rfind("~t")
        && i > 0 && !s[i + 2..].is_empty() && s[i + 2..].chars().all(|c| c.is_ascii_digit()) {
            s = &s[..i];
        }
    for suf in ["::before", "::after"] {
        if let Some(st) = s.strip_suffix(suf) {
            s = st;
            break;
        }
    }
    s
}

impl Scene {
    pub fn load(path: &str) -> Scene {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("scene {path}: {e}"));
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["sanitized"], Value::Bool(true), "{path}: not sanitized");
        assert_eq!(v["engine"], Value::String("WebKitGTK 2.52.6".into()), "{path}: engine pin");
        let mut paths = HashSet::new();
        let mut order = Vec::new();
        let mut rects = HashMap::new();
        for it in v["items"].as_array().unwrap() {
            let Some(o) = it["owner"].as_str() else { continue };
            let p = elem_of_owner(o).to_string();
            let mut cur = p.as_str();
            loop {
                if paths.insert(cur.to_string()) {
                    order.push(cur.to_string());
                }
                match cur.rfind('>') {
                    Some(i) => cur = &cur[..i],
                    None => break,
                }
            }
            if let Some(r) = it["r"].as_array()
                && matches!(it["k"].as_str(), Some("b") | Some("s") | Some("i") | Some("c") | Some("v")) && r.len() == 4 {
                    let rr: Rect = r.iter().map(|n| n.as_f64().unwrap()).collect::<Vec<_>>().try_into().unwrap();
                    let key = if o.ends_with("::before") || o.ends_with("::after") { o.to_string() } else { p.clone() };
                    rects.entry(key).or_insert(rr);
                }
        }
        Scene { text, v, paths, order, rects }
    }
    pub fn viewport(&self) -> (f64, f64) {
        (self.v["viewport"]["w"].as_f64().unwrap(), self.v["viewport"]["h"].as_f64().unwrap())
    }
    pub fn has_path(&self, p: &str) -> bool {
        self.paths.contains(p)
    }
    pub fn rect_at(&self, p: &str) -> Option<Rect> {
        self.rects.get(p).copied()
    }
    /// Direct element children of `parent` (DOM order = [index] within a tag).
    /// html root segment of this capture (profile classes live on <html>).
    pub fn root(&self) -> &str {
        self.v["items"]
            .get(0)
            .and_then(|it| it["owner"].as_str())
            .and_then(|o| o.split('>').next())
            .unwrap_or("html[0]")
    }
    pub fn body(&self) -> String {
        format!("{}>body[0]", self.root())
    }
    pub fn app(&self) -> String {
        let b = self.body();
        self.kid(&b, "div", &[], Some("app")).expect("div#app present in every dash scene")
    }

    pub fn kids(&self, parent: &str) -> Vec<(Seg, String)> {
        let pre = format!("{parent}>");
        let mut out: Vec<(Seg, String)> = self
            .order
            .iter()
            .filter(|p| p.starts_with(&pre) && !p[pre.len()..].contains('>'))
            .map(|p| (parse_seg(p.split('>').next_back().unwrap()), p.clone()))
            .collect();
        out.sort_by_key(|(s, _)| s.idx);
        out
    }
    /// Children of `parent` matching tag/classes/id, DOM order.
    pub fn kids_by(&self, parent: &str, tag: &str, cls: &[&str], id: Option<&str>) -> Vec<String> {
        self.kids(parent).into_iter().filter(|(s, _)| seg_match(s, tag, cls, id)).map(|(_, p)| p).collect()
    }
    pub fn kid(&self, parent: &str, tag: &str, cls: &[&str], id: Option<&str>) -> Option<String> {
        self.kids_by(parent, tag, cls, id).into_iter().next()
    }
    /// First descendant (any depth) matching — used for id-anchored lookups.
    pub fn find_desc(&self, parent: &str, tag: &str, cls: &[&str], id: Option<&str>) -> Option<String> {
        let pre = format!("{parent}>");
        for p in self.order.iter().filter(|p| p.starts_with(&pre)) {
            if seg_match(&parse_seg(p.split('>').next_back().unwrap()), tag, cls, id) {
                return Some(p.clone());
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------------------------
// payload -> layout-module inputs
// ---------------------------------------------------------------------------------------------

use crate::layout::calendar::agenda::AgendaEvent;
use crate::layout::calendar::CalEvent;
use crate::time::tz::Zone;

/// Pinned-today local midnight from a payload `pin = [Y, M(0-based), D, h, m, s]`.
pub fn pin_today(z: &Zone, pin: &[Value]) -> i64 {
    let n = |i: usize| pin[i].as_i64().unwrap();
    z.utc_from_local_pick(n(0), n(1) + 1, n(2), 0, 0, 0, false)
}
/// Wall ms of day-offset `d` from the pinned day at h:mi (DST-safe, same helpers as the gates).
pub fn wall(z: &Zone, today: i64, d: i64, h: i64, mi: i64) -> i64 {
    let base = z.add_days_ms(today, d);
    let l = z.local(base);
    z.utc_from_local(l.year, l.month as i64, l.day as i64, h, mi, 0)
}

/// dash.json events -> calendar `CalEvent`s, mirroring tools/capture/scenes_boot.js exactly
/// (`cal:{owner}`; end = start+dur only when `dur` is set; appOwner only for allDay+owner).
pub fn cal_events(z: &Zone, today: i64, rows: &[Value]) -> Vec<CalEvent> {
    rows.iter()
        .map(|r| {
            let h = r["h"].as_i64().unwrap_or(0);
            let mi = r["mi"].as_i64().unwrap_or(0);
            let start = wall(z, today, r["d"].as_i64().unwrap_or(0), h, mi);
            let end = r["dur"].as_i64().map(|p| start + p * 60_000);
            let owner = r["owner"].as_str().unwrap_or("").to_string();
            let all_day = r["allDay"].as_bool().unwrap_or(false);
            CalEvent {
                start_ms: start,
                end_ms: end,
                all_day,
                title: r["title"].as_str().unwrap_or("").to_string(),
                cal_tag: r["tag"].as_str().unwrap_or("").to_string(),
                cal_color: r["color"].as_str().unwrap_or("").to_string(),
                uid_len: r["uid"].as_str().map(str::chars).map_or(0, |c| c.count()),
                cal_name_len: 0, // scenes_boot gives `cal` no name
                owner_for_sig: owner.clone(),
                owner_raw: owner,
            }
        })
        .collect()
}

/// dash.json events -> agenda `AgendaEvent`s (same scenes_boot mapping).
///
/// `uid`/`id` carry the cache's own fields: 1.5.26's agenda row key is
/// `event:<day>|<stableKey>|…` with `stableKey = uid || id || calendarId || calId`
/// (`calendar-agenda.js` `agendaEventKey`), and the tap resolution needs that identity — a row
/// without one cannot be traced back to its event.
pub fn agenda_events(z: &Zone, today: i64, rows: &[Value]) -> Vec<AgendaEvent> {
    cal_events(z, today, rows)
        .into_iter()
        .enumerate()
        .map(|(i, e)| AgendaEvent {
            uid: rows.get(i).and_then(|r| r["uid"].as_str()).unwrap_or("").to_string(),
            id: String::new(),
            calendar_id: String::new(),
            cal_id: String::new(),
            start_ms: Some(e.start_ms),
            end_ms: e.end_ms,
            all_day: e.all_day,
            title: e.title,
            owner_raw: e.owner_raw,
        })
        .collect()
}

pub fn f64s(r: Rect) -> Vec<Value> {
    r.iter().map(|x| Value::from(*x)).collect()
}
