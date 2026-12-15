//! F3a2b-1a — week-row style remap for rows the S2 capture does not pin.
//!
//! The capture ran with six planned week rows (`div.weekrow[0..=5]`), but the Control card
//! plans up to `0..=6` above + `2..=16` below (the device shows 13). Every element under a
//! planned row the capture lacks used to resolve through the class-signature fallback — for
//! `span.d` that silently picks the alphabetically first `~hash` variant (the today-pill ink),
//! wrong for every non-today cell. A week row's paint is a property of its KIND, not its
//! index: `style_rep` remaps such an owner to a REPRESENTATIVE captured key — a captured row
//! of the SAME kind (alt vs not-alt, never `#currentweek` unless the built row is the current
//! week) carrying a cell with the SAME sorted class set (sun/sat/today/other combinations),
//! with the rest of the path (`>div.dnum[0]>…`, `>span.wx[1]>b[0]`, chip tails) kept verbatim.
//! The remap only ever returns a key that EXISTS in the table, so the resolution is an exact
//! table hit. When no captured cell carries the needed class set there is nothing to
//! represent the element: the old signature fallback runs unchanged (`keys::style` still
//! records a miss when even the signature has no base, exactly as before this remap).
//!
//! F3a2b-1a-perf: `representative` answers from the table's precomputed `RowIndex` (built once
//! in `StyleTable::parse`); `representative_scan` is the original linear implementation, kept
//! as the reference oracle the equivalence test in `tests/daynum_rows.rs` compares against.
use crate::visual::rowindex::{cell_classes, parse_seg, split_weekrow};
use crate::visual::styles::{PaintStyle, StyleTable};

/// Two parsed path segments equal apart from the sibling index (tag, class tokens — order
/// ignored — and id must all match).
fn seg_eq(a: &(String, Vec<String>, Option<String>), b: &(String, Vec<String>, Option<String>)) -> bool {
    a.0 == b.0 && a.2 == b.2 && {
        let (mut x, mut y) = (a.1.clone(), b.1.clone());
        x.sort();
        y.sort();
        x == y
    }
}

/// The representative captured owner key for `owner`, or `None` when nothing in the table can
/// represent it. O(1)-ish: answers from the table's precomputed `RowIndex`; identical to
/// `representative_scan` (asserted key-for-key by `tests/daynum_rows.rs`).
pub fn representative(t: &StyleTable, owner: &str) -> Option<String> {
    t.row_index.representative(owner)
}

/// Reference oracle for tests; O(n) - never call on the build path. The original linear
/// implementation: scans every table key in HashMap order and pools candidates exactly as the
/// remap documents. Deterministic: candidates are taken in sorted key order; only EXISTING
/// table keys are ever returned, so the caller's `for_owner` lookup is an exact hit.
pub fn representative_scan(t: &StyleTable, owner: &str) -> Option<String> {
    let (prefix, row, cell, tail, _) = split_weekrow(owner)?;
    let head = format!("{prefix}>");
    let want_cls = cell.as_deref().and_then(cell_classes);
    let tsegs: Vec<(String, Vec<String>, Option<String>)> = if tail.is_empty() { Vec::new() } else { tail.split('>').filter_map(parse_seg).collect() };
    let mut same_exact: Vec<String> = Vec::new();
    let mut same_relaxed: Vec<String> = Vec::new();
    let mut any_exact: Vec<String> = Vec::new();
    let mut any_relaxed: Vec<String> = Vec::new();
    for k in t.elements.keys() {
        let Some(rest) = k.strip_prefix(&head) else { continue };
        let rsegs: Vec<&str> = rest.split('>').collect();
        let Some(first) = rsegs.first() else { continue };
        if !first.starts_with("div.weekrow") {
            continue;
        }
        let kind_ok = same_row_kind(&row, first);
        // A cell class set the capture only pinned under the OTHER row kind (the month-boundary
        // sun/sat/other cells all landed in row 5 = alt) may still represent: a cell's own
        // paints do not depend on the row tint (asserted by `tests/daynum_rows.rs` across every
        // captured cell of a class set); same-kind candidates win when both exist. A
        // `#currentweek` row only ever represents its own built row.
        if !kind_ok && (want_cls.is_none() || first.contains("#currentweek")) {
            continue;
        }
        let pool: &mut Vec<String> = match (&want_cls, rsegs.get(1)) {
            // remapping the row box itself (no cell segment, no tail): its paint is
            // kind-dependent (`weekrow.alt` tints), so ONLY a same-kind captured row may
            // represent it — and only the captured row keys themselves.
            (None, None) => &mut same_exact,
            (Some(want), Some(cseg)) if cseg.starts_with("div.daycell") && cell_classes(cseg).as_deref() == Some(want.as_slice()) => {
                // tail: EXACT first (built tail verbatim), then same tag+class+id per segment
                // with sibling INDEXES ignored — the capture pinned e.g. `.more` only at the
                // chip-count its scroll state had (`div.more[6]`), never `[4]`.
                let exact_tail = tail.is_empty() || rsegs[2..].join(">") == tail;
                let relaxed_tail = exact_tail
                    || (!tsegs.is_empty()
                        && rsegs.len() == tsegs.len() + 2
                        && rsegs[2..].iter().zip(tsegs.iter()).all(|(s, w)| parse_seg(s).is_some_and(|p| seg_eq(&p, w))));
                if !exact_tail && !relaxed_tail {
                    continue;
                }
                match (kind_ok, exact_tail) {
                    (true, true) => &mut same_exact,
                    (true, false) => &mut same_relaxed,
                    (false, true) => &mut any_exact,
                    (false, false) => &mut any_relaxed,
                }
            }
            _ => continue,
        };
        if k.as_str() != owner {
            pool.push(k.clone());
        }
    }
    for pool in [same_exact, same_relaxed, any_exact, any_relaxed] {
        let mut pool = pool;
        if pool.is_empty() {
            continue;
        }
        pool.sort();
        return pool.into_iter().next();
    }
    None
}

/// True if `cand_seg` (a captured `div.weekrow…` segment) has the same KIND as the built one:
/// the same alt-ness and the same id (a `#currentweek` row may only represent itself).
fn same_row_kind(built_row: &str, cand_seg: &str) -> bool {
    let (_, cls, id) = match parse_seg(cand_seg) {
        Some(x) => x,
        None => return false,
    };
    if !cls.iter().any(|c| c == "weekrow") {
        return false;
    }
    let (_, bcls, bid) = match parse_seg(built_row) {
        Some(x) => x,
        None => return false,
    };
    cls.iter().any(|c| c == "alt") == bcls.iter().any(|c| c == "alt") && id == bid
}

/// `keys::style` with the week-row representative tried BEFORE the class-signature fallback,
/// so every element under a row/cell the capture does not pin resolves to an exact table hit.
/// Fully transparent otherwise: when nothing represents the owner (or the owner is not under a
/// week row) the old path runs unchanged, `keys::style` recording the miss only if even the
/// signature has no base for it — so the recorded `missing` set is exactly what it was before.
pub(crate) fn style_rep<'a>(t: &'a StyleTable, owner: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>) -> Option<&'a PaintStyle> {
    if let Ok(s) = t.for_owner(owner) {
        return Some(s);
    }
    if owner.contains("div.weekrow")
        && let Some(k) = representative(t, owner)
            && let Ok(s) = t.for_owner(&k) {
                return Some(s);
            }
    super::keys::style(t, owner, tag, classes, missing)
}
