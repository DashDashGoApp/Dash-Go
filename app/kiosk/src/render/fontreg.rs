// FontRegistry (T2b): builds the face list the way the 1.5.26 web UI + fontconfig on the dev device resolve it —
// (a) served faces from the dashboard font dir (family/weight read from the font's own name/OS-2 tables,
// never the filename) and (b) system font dirs restricted to the families the UI stacks can reach — and
// implements CSS Fonts L4 §5.2 family-stack order + weight matching, WebKit's synthetic-bold rule, and
// per-glyph fallback. Device truth: Dash-Go_2.0.0_T2_Font_Matrix.md §5 (the dev device WebKitGTK 2.52.6).
use std::io::{Read, Seek, SeekFrom};

use swash::FontRef;

use super::Face;

/// System font directories scanned by `load_faces` (configurable for tests via `load_faces_in`).
pub const DEFAULT_SYSTEM_DIRS: &[&str] = &["/usr/share/fonts"];

/// Lowercase family names the UI can reach through its stacks/generics (matrix §1/§5). Installed system
/// faces outside this list (Quicksand, Lato, Ubuntu, …) are never registered — same as the old hardcoded
/// list, which simply did not contain them. Families inside the list that are NOT installed (Atkinson,
/// Nunito, Noto Sans on the dev device) are naturally skipped, which is CSS stack behavior.
pub const SYSTEM_FAMILY_ALLOWLIST: &[&str] = &[
    "dejavu sans", "dejavu sans mono", "noto sans", "noto sans mono", "atkinson hyperlegible", "nunito",
];

/// CSS generic families → concrete family, as fontconfig resolves them on the dev device (matrix §5 fc-match
/// table). `system-ui`/`ui-sans-serif` → DejaVu Sans (fc-match system-ui = DejaVuSans.ttf). `serif` keeps
/// the old kiosk mapping (DejaVu Sans): no production stack uses it, and DejaVu Serif is not on the
/// allowlist — documented deviation, zero fixture impact. `monospace` → DejaVu Sans Mono (fc-match).
/// `ui-monospace` → **DejaVu Sans (proportional)**: this WebKitGTK's fontconfig does not know
/// ui-monospace as a generic, so fc-match falls through to the default font (matrix §5 line
/// "ui-monospace | DejaVuSans.ttf (proportional)" and §8.3). The pre-T2b kiosk wrongly mapped it to
/// DejaVu Sans Mono; no fixture stack reaches ui-monospace before DejaVu Sans Mono, so goldens are
/// unaffected and the dev device parity now matches the device.
const GENERIC_MAP: &[(&str, &[&str])] = &[
    ("sans-serif", &["dejavu sans"]), ("system-ui", &["dejavu sans"]), ("ui-sans-serif", &["dejavu sans"]),
    ("sans", &["dejavu sans"]), ("serif", &["dejavu sans"]), ("ui-serif", &["dejavu sans"]),
    ("monospace", &["dejavu sans mono"]),
    ("ui-monospace", &["dejavu sans"]),
];

/// `@font-face` size-adjust fallback aliases the UI declares when its bundled faces fail to load
/// (base.css:22-25): `Libre Franklin Fallback` = local('DejaVu Sans') size-adjust 107 %,
/// `DM Mono Fallback` = local('DejaVu Sans Mono') size-adjust 104 %. The family substitution is applied
/// here; the size-adjust factors are NOT applied yet (matrix §8.6 open question — the T1 fixtures always
/// load the bundled faces, so no fixture depends on them).
const ALIAS_MAP: &[(&str, &[&str])] = &[
    ("libre franklin fallback", &["dejavu sans"]),
    ("dm mono fallback", &["dejavu sans mono"]),
];

/// Last-resort chain after the stack is exhausted: fc-match substitutes DejaVu Sans for any unknown
/// family on the dev device (matrix §5), and the old engine appended DejaVu Sans Mono for glyph coverage.
/// CSS spec would stop at the stack; matching fontconfig/old behavior keeps fixture parity (unknown
/// named families inside a stack are still skipped per CSS, never substituted mid-stack).
const LAST_RESORT: &[&str] = &["dejavu sans", "dejavu sans mono"];

// ---------------------------------------------------------------- registry build

/// Build the face list from the served-font dir plus `DEFAULT_SYSTEM_DIRS` (production entry point;
/// `render::load_faces` re-exports this).
pub fn load_faces(dash_dir: &str) -> Vec<Face> { load_faces_in(dash_dir, DEFAULT_SYSTEM_DIRS) }

/// Testable build: `dash_dir` faces are registered as-is (installer-served files), `sys_dirs` faces are
/// registered only if allowlisted, non-italic, and not a duplicate (family, weight) of an earlier face.
pub fn load_faces_in(dash_dir: &str, sys_dirs: &[&str]) -> Vec<Face> {
    let mut faces: Vec<Face> = Vec::new();
    // (a) served faces: every readable font file in the dashboard font dir, sorted for determinism
    let mut files = list_font_files(dash_dir);
    files.sort();
    for f in files {
        if let Some(fs) = load_face_file(&f, false, &faces) { faces.extend(fs); }
    }
    // (b) system faces: recursive walk, allowlisted families only, dash-dir wins on (family, weight)
    for d in sys_dirs {
        let mut files = walk_font_files(std::path::Path::new(d), 4);
        files.sort();
        for f in files {
            if let Some(fs) = load_face_file(&f, true, &faces) { faces.extend(fs); }
        }
    }
    faces
}

fn list_font_files(dir: &str) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| is_font_path(p)).collect()).unwrap_or_default()
}

fn walk_font_files(dir: &std::path::Path, depth: u32, ) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() { if depth > 0 { out.extend(walk_font_files(&p, depth - 1)); } }
        else if is_font_path(&p) { out.push(p); }
    }
    out
}

fn is_font_path(p: &std::path::Path) -> bool {
    // .ttcf collections are skipped: none of the allowlisted families ships as a collection on the
    // supported images (DejaVu/Noto/Atkinson/Nunito are all single-face .ttf)
    match p.extension().and_then(|x| x.to_str()) {
        Some(e) => matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf"),
        None => false,
    }
}

/// Parse one font file. `sys` marks a system-dir file: only allowlisted, non-italic faces that are not
/// a (family, weight) duplicate of an earlier (served) face are registered.
fn load_face_file(path: &std::path::Path, sys: bool, seen: &[Face]) -> Option<Vec<Face>> {
    let metas = probe_face(path)?;
    let mut out = Vec::new();
    for (i, m) in metas.iter().enumerate() {
        if m.italic || m.family.is_empty() { continue; }
        if sys {
            if !SYSTEM_FAMILY_ALLOWLIST.contains(&m.family.as_str()) { continue; }
            if seen.iter().any(|f| f.name == m.family && f.weight == m.weight) { continue; }
        }
        let b: &'static [u8] = Box::leak(std::fs::read(path).ok()?.into_boxed_slice());
        let font = FontRef::from_index(b, i)?;
        out.push(Face { name: Box::leak(m.family.clone().into_boxed_str()), weight: m.weight, font });
    }
    (!out.is_empty()).then_some(out)
}

/// Read just enough of the file (table directory + name + OS/2 tables) to classify every face in it.
fn probe_face(path: &std::path::Path) -> Option<Vec<FaceMeta>> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > 64 * 1024 * 1024 { return None; }
    let mut head = vec![0u8; 12 + 16 * 256];
    let n = f.read(&mut head).ok()?;
    head.truncate(n);
    let tag = u32::from_be_bytes(head[0..4].try_into().ok()?);
    let offsets: Vec<u32> = match tag {
        0x0001_0000 | 0x4F54_544F /* OTTO */ | 0x7472_7565 /* true */ => vec![0],
        0x7474_6366 /* ttcf */ => {
            let cnt = u32::from_be_bytes(head[8..12].try_into().ok()?) as usize;
            (0..cnt.min(64)).filter_map(|i| Some(u32::from_be_bytes(head.get(12 + 4 * i..16 + 4 * i)?.try_into().ok()?))).collect()
        }
        _ => return None,
    };
    let mut out = Vec::new();
    for off in offsets {
        out.push(probe_sfnt(&mut f, len, off, &head)?.unwrap_or(FaceMeta { family: String::new(), weight: 400, italic: false }));
    }
    Some(out)
}

#[derive(Clone)]
struct FaceMeta { family: String, weight: u32, italic: bool }

/// None = malformed font (skip file); Some(Err-style) uses an empty family for unreadable faces.
fn probe_sfnt(f: &mut std::fs::File, len: u64, off: u32, head: &[u8]) -> Option<Option<FaceMeta>> {
    let off = off as usize;
    if off + 12 > len as usize { return None; }
    let dir = if off == 0 { head.to_vec() } else {
        let mut b = vec![0u8; 12 + 16 * 64];
        f.seek(SeekFrom::Start(off as u64)).ok()?;
        let n = f.read(&mut b).ok()?;
        b.truncate(n);
        b
    };
    if dir.len() < 12 { return None; }
    let num = u16::from_be_bytes(dir[4..6].try_into().ok()?) as usize;
    let mut name_tab = None; let mut os2 = None;
    for i in 0..num {
        let r = 12 + 16 * i;
        if r + 16 > dir.len() { break; }
        let tag = &dir[r..r + 4];
        let (to, tl) = (u32::from_be_bytes(dir[r + 8..r + 12].try_into().ok()?), u32::from_be_bytes(dir[r + 12..r + 16].try_into().ok()?));
        if tl > 8 * 1024 * 1024 || to as u64 + tl as u64 > len { continue; }
        if tag == b"name" { name_tab = Some((to, tl)); } else if tag == b"OS/2" { os2 = Some((to, tl)); }
    }
    let mut read = |span: (u32, u32)| -> Option<Vec<u8>> {
        let mut b = vec![0u8; span.1 as usize];
        f.seek(SeekFrom::Start(span.0 as u64)).ok()?;
        f.read_exact(&mut b).ok()?;
        Some(b)
    };
    let nm = read(name_tab?)?;
    let mut m = FaceMeta { family: String::new(), weight: 400, italic: false };
    m.family = name_string(&nm, 16).or_else(|| name_string(&nm, 1)).unwrap_or_default();
    m.family = normalize_family(&m.family);
    if let Some(t) = os2 {
        let t = read(t)?;
        if t.len() >= 64 {
            m.weight = u16::from_be_bytes(t[4..6].try_into().ok()?) as u32;
            let fsel = u16::from_be_bytes(t[62..64].try_into().ok()?);
            m.italic = fsel & 0x01 != 0 || (t.len() >= 96 && fsel & 0x200 != 0);
        }
    }
    Some(Some(m))
}

/// Prefer the Unicode-platform records, then Mac Roman; UTF-16BE / simple latin1 decode.
fn name_string(nm: &[u8], id: u16) -> Option<String> {
    if nm.len() < 6 { return None; }
    let (count, so) = (u16::from_be_bytes(nm[2..4].try_into().ok()?) as usize, u16::from_be_bytes(nm[4..6].try_into().ok()?) as usize);
    let mut best: Option<(u8, String)> = None; // (priority, value)
    for i in 0..count {
        let r = 6 + 12 * i;
        if r + 12 > nm.len() { break; }
        let (pid, nid, l, o) = (u16::from_be_bytes(nm[r..r + 2].try_into().ok()?), u16::from_be_bytes(nm[r + 6..r + 8].try_into().ok()?),
            u16::from_be_bytes(nm[r + 8..r + 10].try_into().ok()?) as usize, u16::from_be_bytes(nm[r + 10..r + 12].try_into().ok()?) as usize);
        if nid != id { continue; }
        let prio = match pid { 3 => 0, 1 => 1, 0 => 2, _ => continue };
        let Some(v) = nm.get(so + o..so + o + l) else { continue };
        let s = if pid == 3 {
            v.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as u32).filter_map(char::from_u32).collect()
        } else { v.iter().map(|&b| b as char).collect::<String>() };
        if s.trim().is_empty() { continue; }
        if best.as_ref().is_none_or(|(p, _)| prio < *p) { best = Some((prio, s)); }
    }
    best.map(|(_, s)| s)
}

fn normalize_family(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

// ---------------------------------------------------------------- CSS matching

/// CSS Fonts L4 §5.2 weight match within one family (search orders transcribed from the spec, "font-weight
/// is matched next"; identical in CSS Fonts 3 §4.6). Lower score wins; each spec branch gets a disjoint
/// score band so sorting by score reproduces the branch order exactly:
///   400 ≤ desired ≤ 500: [desired,500] ascending, then <desired descending, then >500 ascending
///   desired < 400:       ≤desired descending, then >desired ascending
///   desired > 500:       ≥desired ascending, then <desired descending   (identical scoring to the old
///                        R0b scorer, so provably zero change for this band)
/// Verified by tests/fontreg.rs::weight_matches_css_search_orders: the score order equals the spec order
/// for every subset of {100,200,…,1000} × desired 1..=1000, and the pick equals the old scorer's on every
/// face set the registry can produce (the old scorer's two deviations from spec — face ≤ desired for
/// desired < 400, and a [desired,500] face for 400 < desired < 500 — need faces no real family has).
pub fn weight_score(desired: u32, face: u32) -> u64 {
    let (d, f) = (desired as i64, face as i64);
    if d < 400 {
        if f <= d { (d - f) as u64 } else { 1000 + (f - d) as u64 }
    } else if d <= 500 {
        if f >= d && f <= 500 { (f - d) as u64 }
        else if f < d { 500 + (d - f) as u64 }
        else { 1500 + (f - 500) as u64 }
    } else {
        if f >= d { (f - d) as u64 } else { 1000 + (d - f) as u64 }
    }
}

/// WebKit synthetic bold (Skia embolden + advance skew), as replayed in R0b: requests >= 600 matched to
/// a face lighter than 600 (a non-bold face — DM Mono-500 asked at 600-900 fake-bolds, matrix §3).
/// A real Bold face (>= 600, e.g. DejaVu Bold / Atkinson Bold) satisfies any >= 600 request unsynthesized
/// (matrix §3: "850/900 readable → 700 face, no synthesis"; "DM Mono 600 → fake bold"). The task-note
/// variant "matched <= desired-200" would *miss* the matrix's headline synthetic case (DM Mono 500 asked
/// at 600: 500 > 600-200), so the WebKit threshold (matched < 600) is the one kept; fixture goldens agree.
fn synthetic_bold(desired: u32, matched_weight: u32) -> bool { desired >= 600 && matched_weight < 600 }

/// Resolve one stack token to the concrete family names to try, in order.
fn expand_family(fam: &str) -> &'static [&'static str] {
    for (k, v) in GENERIC_MAP { if *k == fam { return v; } }
    for (k, v) in ALIAS_MAP { if *k == fam { return v; } }
    &[]
}

/// Pick the face index painting `ch` from `stack` at CSS `weight`, plus the synthetic-bold flag.
/// Family-stack order (CSS), per-glyph fallback (if a matched family lacks `ch`, continue down the
/// stack), then the LAST_RESORT chain (fontconfig last-resort parity — unknown *named* families inside
/// the stack are skipped, never substituted: fontconfig substitution only governs generics/last resort,
/// matrix §5 preamble "governs only local() faces and generic families").
pub fn pick(faces: &[Face], stack: &str, weight: u32, ch: char) -> Option<(usize, bool)> {
    pick_in(faces, &parse_stack(stack), weight, ch)
}

/// [`pick`](pick)'s body over an ALREADY-PARSED family list — the form `render::pickcache` memoises
/// (FX41/R14: the parse + lowercase of the CSS stack was re-done for every character of every run).
pub(crate) fn pick_in(faces: &[Face], fams: &[String], weight: u32, ch: char) -> Option<(usize, bool)> {
    for fam in fams {
        let concrete: &[&str] = if fam.is_empty() { &[] } else { expand_family(fam) };
        let f: &str = fam;
        let targets: &[&str] = if !concrete.is_empty() { concrete } else { std::slice::from_ref(&f) };
        for t in targets {
            if let Some(p) = pick_family(faces, t, weight, ch) { return Some(p); }
        }
    }
    for t in LAST_RESORT {
        if let Some(p) = pick_family(faces, t, weight, ch) { return Some(p); }
    }
    None
}

/// Stack split on ',' with CSS string-token cleanup + lowercasing (same normalization the old engine
/// used, so family lookup is byte-compatible with the hardcoded face names).
pub(crate) fn parse_stack(stack: &str) -> Vec<String> {
    stack.split(',')
        .map(|t| t.trim().trim_matches('"').trim_matches('\'').trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Best-weight face of one concrete family covering `ch`; None = family absent or lacks the glyph
/// (CSS: per-glyph fallback continues with the next family in the stack).
fn pick_family(faces: &[Face], family: &str, weight: u32, ch: char) -> Option<(usize, bool)> {
    let mut best: Option<(usize, u64)> = None;
    for (i, fc) in faces.iter().enumerate() {
        if fc.name != family { continue; }
        if fc.font.charmap().map(ch) == 0 { continue; }
        let s = weight_score(weight, fc.weight);
        if best.is_none_or(|(_, bs)| s < bs) { best = Some((i, s)); }
    }
    best.map(|(i, _)| (i, synthetic_bold(weight, faces[i].weight)))
}
