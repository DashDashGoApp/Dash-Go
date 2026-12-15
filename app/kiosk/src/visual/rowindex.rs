//! F3a2b-1a-perf — the precomputed index behind `scene_build::rowkeys::representative`.
//!
//! `representative_scan` gets the answer right but pays a linear walk over every element key
//! (~726) with per-key string parsing and clones, and the calendar asks it ~6 times per cell per
//! dashboard build. `RowIndex` is built ONCE per style table (in `StyleTable::parse`, its only
//! constructor) and answers the same question from pre-grouped maps: every element key under a
//! `div.weekrow` is bucketed by path prefix, row kind (alt-ness + id), sorted cell-class set and
//! tail — an exact-raw-tail map plus an index-insensitive tail-signature map — and each bucket
//! keeps its candidate keys sorted, so the scan's 4-pool priority (same-kind exact → same-kind
//! relaxed → other-kind exact → other-kind relaxed, the `#currentweek` rule, the row-box rule,
//! never the owner itself) is reproduced exactly. `tests/daynum_rows.rs` asserts the two answers
//! agree key-for-key on every built owner and every captured key rewritten to rows 6..=12.
use std::collections::HashMap;

/// `(tag, classes, id)` of one owner-key segment `div.a.b#c[3]` (the `[i]` index is dropped).
pub(crate) fn parse_seg(s: &str) -> Option<(String, Vec<String>, Option<String>)> {
    let head = s.split('[').next()?;
    let mut parts = head.split('.');
    let tag = parts.next()?.to_string();
    let mut classes = Vec::new();
    let mut id = None;
    for p in parts {
        match p.split_once('#') {
            Some((c, i)) => {
                if !c.is_empty() {
                    classes.push(c.to_string());
                }
                id = Some(i.to_string());
            }
            None => {
                if !p.is_empty() {
                    classes.push(p.to_string());
                }
            }
        }
    }
    Some((tag, classes, id))
}

/// Sorted class tokens of a `div.daycell…` segment, `daycell` itself excluded.
pub(crate) fn cell_classes(seg: &str) -> Option<Vec<String>> {
    let (_, mut cls, _) = parse_seg(seg)?;
    cls.retain(|c| c != "daycell");
    cls.sort();
    Some(cls)
}

/// The element path prefix before the `div.weekrow…` segment, the row segment itself, the
/// optional `div.daycell…` segment right after it, the tail after the cell (each `>`-joined as in
/// an owner key), and whether the row segment is the LAST segment (a bare row-box key). `None`
/// for any owner not under a week row.
pub(crate) fn split_weekrow(owner: &str) -> Option<(String, String, Option<String>, String, bool)> {
    let segs: Vec<&str> = owner.split('>').collect();
    let wi = segs.iter().position(|s| s.starts_with("div.weekrow"))?;
    let prefix = segs[..wi].join(">");
    let row = segs[wi].to_string();
    let has_cell = segs.get(wi + 1).is_some_and(|s| s.starts_with("div.daycell"));
    let cell = has_cell.then(|| segs[wi + 1].to_string());
    let tail = if has_cell { segs[wi + 2..].join(">") } else { String::new() };
    Some((prefix, row, cell, tail, wi + 1 == segs.len()))
}

/// Index-insensitive signature of a tail: every segment reduced to tag + sorted classes + id
/// (the same equality the scan's `seg_eq` compares), re-joined with `>`. Class tokens contain no
/// `.`, `#` or `>` (they come from `.`-split heads and never keep a `#`), so equal signatures
/// mean equal segment-wise structure.
fn tail_sig(tail: &str) -> String {
    tail.split('>')
        .filter_map(parse_seg)
        .map(|(tag, mut cls, id)| {
            cls.sort();
            let mut s = tag;
            for c in cls {
                s.push('.');
                s.push_str(&c);
            }
            if let Some(i) = id {
                s.push('#');
                s.push_str(&i);
            }
            s
        })
        .collect::<Vec<_>>()
        .join(">")
}

/// Row kind equality (`same_row_kind` minus the `weekrow`-class presence check): alt-ness + id.
type Kind = (bool, Option<String>);

/// Smallest key in a sorted pool that is not the owner itself (the scan never returns `owner`).
fn first_ne<'a>(pool: &'a [String], owner: &str) -> Option<&'a String> {
    pool.iter().find(|k| k.as_str() != owner)
}

/// Every captured cell key under one (prefix, cell-class set), bucketed for the 4-pool lookup.
#[derive(Debug, Clone, Default)]
struct CellGroup {
    /// All candidates of each kind, any tail — the same-kind pool when the owner tail is empty
    /// (the scan treats an empty owner tail as an EXACT match against every candidate tail).
    kind_all: HashMap<Kind, Vec<String>>,
    /// (kind, exact raw tail) -> candidates.
    kind_exact: HashMap<Kind, HashMap<String, Vec<String>>>,
    /// (kind, tail signature) -> candidates (superset of `kind_exact`: an exact tail also
    /// matches its own signature; the pool priority makes that harmless).
    kind_relaxed: HashMap<Kind, HashMap<String, Vec<String>>>,
    /// Exact raw tail -> candidates of ANY kind without `#currentweek` in their row segment.
    all_exact: HashMap<String, Vec<String>>,
    /// Tail signature -> the same non-`#currentweek` candidates.
    all_relaxed: HashMap<String, Vec<String>>,
    /// Any-tail non-`#currentweek` candidates — the other-kind pool for an empty owner tail.
    all_anytail: Vec<String>,
}

impl CellGroup {
    fn push_kind(&mut self, k: &str, kind: &Kind, tail: &str) {
        self.kind_all.entry(kind.clone()).or_default().push(k.to_string());
        self.kind_exact.entry(kind.clone()).or_default().entry(tail.to_string()).or_default().push(k.to_string());
        self.kind_relaxed.entry(kind.clone()).or_default().entry(tail_sig(tail)).or_default().push(k.to_string());
    }

    fn push_other(&mut self, k: &str, tail: &str) {
        self.all_exact.entry(tail.to_string()).or_default().push(k.to_string());
        self.all_relaxed.entry(tail_sig(tail)).or_default().push(k.to_string());
        self.all_anytail.push(k.to_string());
    }

    /// The 4-pool answer for an owner whose cell class set selected this group. `tail` is the
    /// owner's raw tail, `sig` its signature (both empty for a cell-box owner).
    fn representative(&self, kind: &Kind, tail: &str, sig: &str, owner: &str) -> Option<String> {
        if tail.is_empty() {
            if let Some(k) = self.kind_all.get(kind).and_then(|p| first_ne(p, owner)) {
                return Some(k.clone());
            }
            return first_ne(&self.all_anytail, owner).cloned();
        }
        if let Some(k) = self.kind_exact.get(kind).and_then(|m| m.get(tail)).and_then(|p| first_ne(p, owner)) {
            return Some(k.clone());
        }
        if let Some(k) = self.kind_relaxed.get(kind).and_then(|m| m.get(sig)).and_then(|p| first_ne(p, owner)) {
            return Some(k.clone());
        }
        if let Some(k) = self.all_exact.get(tail).and_then(|p| first_ne(p, owner)) {
            return Some(k.clone());
        }
        self.all_relaxed.get(sig).and_then(|p| first_ne(p, owner)).cloned()
    }

    fn sort_all(&mut self) {
        let CellGroup { kind_all, kind_exact, kind_relaxed, all_exact, all_relaxed, all_anytail } = self;
        for v in kind_all.values_mut() {
            v.sort();
        }
        for m in kind_exact.values_mut() {
            for v in m.values_mut() {
                v.sort();
            }
        }
        for m in kind_relaxed.values_mut() {
            for v in m.values_mut() {
                v.sort();
            }
        }
        for v in all_exact.values_mut() {
            v.sort();
        }
        for v in all_relaxed.values_mut() {
            v.sort();
        }
        all_anytail.sort();
    }
}

/// O(1)-ish equivalent of `scene_build::rowkeys::representative_scan`; see the module docs.
#[derive(Debug, Clone, Default)]
pub struct RowIndex {
    /// prefix -> (alt, id) -> the bare row-box keys of that kind (row segment is the whole tail).
    rowbox: HashMap<String, HashMap<Kind, Vec<String>>>,
    /// prefix -> sorted cell-class set -> the group of captured cell keys under it.
    cells: HashMap<String, HashMap<Vec<String>, CellGroup>>,
}

impl RowIndex {
    /// Group every week-row element key of the table once, buckets sorted.
    pub fn build<V>(elements: &HashMap<String, V>) -> Self {
        let mut idx = Self::default();
        for k in elements.keys() {
            let Some((prefix, row, cell, tail, last)) = split_weekrow(k) else { continue };
            if prefix.is_empty() {
                // The scan matches candidates by stripping `prefix>` — an empty prefix means the
                // literal head `>`, which no element key starts with, so such owners never match.
                continue;
            }
            let Some((_, rcls, rid)) = parse_seg(&row) else { continue };
            let has_wr = rcls.iter().any(|c| c == "weekrow");
            let alt = rcls.iter().any(|c| c == "alt");
            let cur = row.contains("#currentweek");
            let Some(cseg) = cell else {
                // A row box may only be represented by a captured row of the SAME kind
                // (alt-ness + id); the scan skips every other candidate for it.
                if last && has_wr {
                    idx.rowbox.entry(prefix).or_default().entry((alt, rid)).or_default().push(k.clone());
                }
                continue;
            };
            let Some(wcls) = cell_classes(&cseg) else { continue };
            let g = idx.cells.entry(prefix).or_default().entry(wcls).or_default();
            if has_wr {
                let kind = (alt, rid);
                g.push_kind(k, &kind, &tail);
                if !cur {
                    g.push_other(k, &tail);
                }
            } else if !cur {
                // Never `same_row_kind`, but it may still represent through the other-kind pool.
                g.push_other(k, &tail);
            }
        }
        for m in idx.rowbox.values_mut() {
            for v in m.values_mut() {
                v.sort();
            }
        }
        for m in idx.cells.values_mut() {
            for g in m.values_mut() {
                g.sort_all();
            }
        }
        idx
    }

    /// The representative captured key for `owner`, identical to `representative_scan(t, owner)`.
    pub fn representative(&self, owner: &str) -> Option<String> {
        let (prefix, row, cell, tail, _) = split_weekrow(owner)?;
        if prefix.is_empty() {
            return None;
        }
        let (_, bcls, bid) = parse_seg(&row)?;
        let kind = (bcls.iter().any(|c| c == "alt"), bid);
        let Some(cseg) = cell else {
            let pool = self.rowbox.get(&prefix)?.get(&kind)?;
            return first_ne(pool, owner).cloned();
        };
        let want = cell_classes(&cseg)?;
        let grp = self.cells.get(&prefix)?.get(&want)?;
        let sig = if tail.is_empty() { String::new() } else { tail_sig(&tail) };
        grp.representative(&kind, &tail, &sig, owner)
    }
}
