//! F3a2 — PAINT THE ACTIVE THEME: substitute the theme palette through the F3a1 colour-slot
//! maps to derive a themed style table from the committed (basic-theme) capture.
//!
//! * `fixtures/themes/basic_palette.json` — the effective `basic` palette (the 1.5.26 `:root`
//!   defaults) plus the sentinel marker colours used by the slot capture.
//! * `fixtures/themes/slots_<vp>.json` — for every colour field of the style table:
//!   `{"var": "--x"}` (direct theme var), `{"literal": true}` (never themed), or
//!   `{"derived": "<raw string containing marker colours>"}`.
//! * `src/visual/themes_gen.rs` — every 1.5.26 theme as (CSS var, value).
//!
//! The effective palette is the basic palette overlaid with the theme's vars; an unknown or
//! missing theme yields the bare basic palette (the same `:root` fallback 1.5.26 applies).
//! The substitution rules are the ones `tests/theme_slots.rs` (F3a1) pins against the committed
//! table — this module is that logic as the production code path: `basic` must reproduce the
//! committed table, and `thanksgiving` must match a real WebKitGTK capture of the dashboard in
//! that theme (both asserted in `tests/theme_apply.rs`).
//!
//! Caching contract: the themed table is produced ONCE per theme change
//! ([`ThemedStyles::ensure`]) and parsed into a [`StyleTable`]; the frame path only reads the
//! parsed table, it never re-substitutes.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use super::styles::StyleTable;
use super::themes_gen::theme;

/// WebKitGTK 2.52.6 serialises computed alpha from the 8-bit stored value using the
/// shortest decimal (<= 3 fraction digits) that rounds back to the same byte.
/// Empirically pinned on dg-webkit:2.52.6: 0.022 -> 0.024, 0.045 -> 0.043, 0.1216 -> 0.12.
pub fn fmt_alpha(a: f64) -> String {
    let byte = (a.clamp(0.0, 1.0) * 255.0).round() as i64;
    for nd in 1..=3usize {
        let s = format!("{:.*}", nd, byte as f64 / 255.0);
        if (s.parse::<f64>().unwrap() * 255.0).round() as i64 == byte {
            return s.trim_end_matches('0').to_string();
        }
    }
    unreachable!()
}

/// The committed-table serialisation of an effective palette source colour value.
pub fn normalize(src: &str) -> String {
    let s = src.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let (r, g, b) = match hex.len() {
            6 => (
                u32::from_str_radix(&hex[0..2], 16).unwrap(),
                u32::from_str_radix(&hex[2..4], 16).unwrap(),
                u32::from_str_radix(&hex[4..6], 16).unwrap(),
            ),
            3 => (
                u32::from_str_radix(&hex[0..1], 16).unwrap() * 17,
                u32::from_str_radix(&hex[1..2], 16).unwrap() * 17,
                u32::from_str_radix(&hex[2..3], 16).unwrap() * 17,
            ),
            _ => panic!("unhandled hex {s:?}"),
        };
        return format!("rgb({r}, {g}, {b})");
    }
    let inner = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|t| t.strip_suffix(')'))
        .unwrap_or_else(|| panic!("unhandled palette value {s:?}"));
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    let (r, g, b) = (parts[0], parts[1], parts[2]);
    match parts.len() {
        3 => format!("rgb({r}, {g}, {b})"),
        4 => {
            let a: f64 = parts[3].parse().expect("alpha");
            if a == 1.0 {
                format!("rgb({r}, {g}, {b})")
            } else {
                format!("rgba({r}, {g}, {b}, {})", fmt_alpha(a))
            }
        }
        _ => panic!("unhandled rgb form {s:?}"),
    }
}

/// The `r, g, b` core of a palette var's normalised colour.
fn basic_core(palette: &BTreeMap<String, String>, var: &str) -> String {
    let n = normalize(palette.get(var).unwrap_or_else(|| panic!("palette var {var}")));
    let inner = &n[n.find('(').unwrap() + 1..n.len() - 1];
    inner
        .split(',')
        .map(str::trim)
        .take(3)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Replace every marker occurrence (bare or alpha-wrapped) inside a derived string.
pub fn substitute(raw: &str, palette: &BTreeMap<String, String>, var_of: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut pos = 0usize;
    let bytes = raw.as_bytes();
    // a marker occurs either bare `rgb(251, 252, N)` or alpha-wrapped `rgba(251, 252, N, a)`;
    // the needle alone is not enough — `rgba(0, 0, 0, 0)` can end in "0, 0, " right before it
    while let Some(rel) = raw[pos..].find("251, 252, ") {
        let abs = pos + rel;
        let pre = if raw[..abs].ends_with("rgba(") {
            "rgba("
        } else if raw[..abs].ends_with("rgb(") {
            "rgb("
        } else {
            // "251, 252, " not preceded by rgb(/rgba( — not a marker; copy through.
            out.push_str(&raw[pos..abs + "251, 252, ".len()]);
            pos = abs + "251, 252, ".len();
            continue;
        };
        // copy the text before the marker, skipping the marker's own `rgb(`/`rgba(` prefix
        out.push_str(&raw[pos..abs - pre.len()]);
        let chan_end = abs + "251, 252, ".len();
        let close = match memchr_bracket(bytes, chan_end) {
            Some(c) => c,
            None => panic!("marker channel value not closed in {raw:?}"),
        };
        let inner = &raw[chan_end..close];
        if pre == "rgb(" {
            let bare = format!("rgb(251, 252, {})", inner.trim());
            let var = var_of
                .get(&bare)
                .unwrap_or_else(|| panic!("unknown marker {bare} in derived string"));
            out.push_str(&normalize(palette.get(var).unwrap()));
        } else {
            // alpha-wrapped marker: keep the computed alpha, restore the source rgb triple
            let (n, a) = inner.split_once(',').expect("rgba marker parts");
            let bare = format!("rgb(251, 252, {})", n.trim());
            let var = var_of
                .get(&bare)
                .unwrap_or_else(|| panic!("unknown marker {bare} in derived string"));
            let a: f64 = a.trim().parse().expect("wrapped alpha");
            out.push_str(&format!("rgba({}, {})", basic_core(palette, var), fmt_alpha(a)));
        }
        pos = close + 1;
    }
    out.push_str(&raw[pos..]);
    out
}

/// index of the ')' closing the colour function whose argument tail starts at `from`
fn memchr_bracket(b: &[u8], from: usize) -> Option<usize> {
    b[from..].iter().position(|&c| c == b')').map(|i| from + i)
}

/// Read a colour field of a style object: plain ("color", "bg", "sh", "bgi") or indexed
/// ("bc[2]", "out[2]") — exactly the property names the slot maps use.
pub fn get_field<'a>(style: &'a Value, prop: &str) -> Option<&'a str> {
    if let Some(i) = prop.strip_prefix("bc[").and_then(|t| t.strip_suffix(']')) {
        return style.get("bc")?.get(i.parse::<usize>().ok()?)?.as_str();
    }
    if let Some(i) = prop.strip_prefix("out[").and_then(|t| t.strip_suffix(']')) {
        return style.get("out")?.get(i.parse::<usize>().ok()?)?.as_str();
    }
    style.get(prop).and_then(Value::as_str)
}

fn set_field(style: &mut Value, prop: &str, val: &str) -> bool {
    if let Some(i) = prop.strip_prefix("bc[").and_then(|t| t.strip_suffix(']')) {
        return match style.get_mut("bc").and_then(Value::as_array_mut).and_then(|a| a.get_mut(i.parse::<usize>().ok()?)) {
            Some(v) => { *v = Value::String(val.to_string()); true }
            None => false,
        };
    }
    if let Some(i) = prop.strip_prefix("out[").and_then(|t| t.strip_suffix(']')) {
        return match style.get_mut("out").and_then(Value::as_array_mut).and_then(|a| a.get_mut(i.parse::<usize>().ok()?)) {
            Some(v) => { *v = Value::String(val.to_string()); true }
            None => false,
        };
    }
    match style.get_mut(prop) {
        Some(v) => { *v = Value::String(val.to_string()); true }
        None => false,
    }
}

/// The fixture palette + marker table (from `fixtures/themes/basic_palette.json`).
#[derive(Debug, Clone)]
pub struct ThemeFixtures {
    /// The effective `basic` palette: var -> raw value (hex/rgba as in 1.5.26 `:root`).
    pub basic: BTreeMap<String, String>,
    /// marker colour -> var (the sentinel triplets back to the CSS var they stood for).
    pub var_of: BTreeMap<String, String>,
}

impl ThemeFixtures {
    pub fn load(palette_json: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(palette_json).map_err(|e| format!("read {}: {e}", palette_json.display()))?;
        let doc: Value = serde_json::from_str(&raw).map_err(|e| format!("parse palette: {e}"))?;
        let basic: BTreeMap<String, String> =
            serde_json::from_value(doc["palette"].clone()).map_err(|e| format!("palette map: {e}"))?;
        let markers: BTreeMap<String, String> =
            serde_json::from_value(doc["markers"].clone()).map_err(|e| format!("markers map: {e}"))?;
        Ok(ThemeFixtures { basic, var_of: markers.iter().map(|(v, m)| (m.clone(), v.clone())).collect() })
    }
}

/// Effective palette for a theme slug: basic overlaid with the theme vars. Unknown theme (or
/// `basic`) = basic alone — 1.5.26 keeps the `:root` values for any var a theme omits, which
/// the overlay reproduces exactly.
pub fn effective_palette(theme_name: &str, fx: &ThemeFixtures) -> BTreeMap<String, String> {
    let mut p = fx.basic.clone();
    if let Some(vars) = theme(theme_name) {
        for (k, v) in vars {
            p.insert((*k).to_string(), (*v).to_string());
        }
    }
    p
}

/// Resolve one slot class to its themed value (`None` = literal slot: keep the committed value).
fn slot_value(cls: &Value, eff: &BTreeMap<String, String>, var_of: &BTreeMap<String, String>, committed: &str) -> Option<String> {
    if let Some(var) = cls.get("var").and_then(Value::as_str) {
        return Some(normalize(eff.get(var).unwrap_or_else(|| panic!("slot var {var} missing from effective palette"))));
    }
    if cls.get("literal").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(raw) = cls.get("derived").and_then(Value::as_str) {
        return Some(substitute(raw, eff, var_of));
    }
    let _ = committed;
    unreachable!("slot class must be var/literal/derived (enforced by tests/theme_slots.rs)")
}

/// Theme one style-table JSON document (already parsed) in place: every element colour field
/// with a slot row, every shared signature style (all owners sharing a signature agree on the
/// themed value or this reports a conflict), and `bodyBg` when it is the `--bg` colour.
pub fn themed_value(styles: &Value, slots: &Value, eff: &BTreeMap<String, String>, fx: &ThemeFixtures) -> Result<Value, Vec<String>> {
    let mut out = styles.clone();
    let mut problems: Vec<String> = Vec::new();
    let slot_rows = match slots.get("slots").and_then(Value::as_object) {
        Some(m) => m,
        None => return Err(vec!["slots document has no \"slots\" object".to_string()]),
    };
    // signature -> (prop -> themed value), built from every element sharing it; a second owner
    // disagreeing on a themed value is a real theming ambiguity and gets reported.
    let mut sig_theme: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();

    if let Some(elems) = out.get_mut("elements").and_then(Value::as_array_mut) {
        for e in elems.iter_mut() {
            let owner = e.get("owner").and_then(Value::as_str).unwrap_or("").to_string();
            let Some(row) = slot_rows.get(&owner).and_then(Value::as_object) else { continue };
            let sig = e.get("sig").and_then(Value::as_str).map(str::to_string);
            for (prop, cls) in row {
                let committed = match get_field(e, prop) {
                    Some(c) => c.to_string(),
                    None => {
                        problems.push(format!("slot {owner} {prop}: field not in style"));
                        continue;
                    }
                };
                let themed = match slot_value(cls, eff, &fx.var_of, &committed) {
                    None => continue, // literal: not themed
                    Some(t) => t,
                };
                if themed != committed && !set_field(e, prop, &themed) {
                    problems.push(format!("slot {owner} {prop}: set failed"));
                }
                if let Some(sig) = &sig {
                    let m = sig_theme.entry(sig.clone()).or_default();
                    match m.get(prop.as_str()).cloned() {
                        Some(prev) if prev != themed => {
                            problems.push(format!("signature {sig} {prop}: owners disagree ({prev:?} vs {themed:?})"))
                        }
                        None => {
                            m.insert(prop.clone(), themed);
                        }
                        Some(_) => {}
                    }
                }
            }
        }
    } else {
        problems.push("style document has no \"elements\" array".to_string());
    }

    if let Some(sigs) = out.get_mut("signatures").and_then(Value::as_object_mut) {
        for (sig, style) in sigs.iter_mut() {
            if let Some(props) = sig_theme.get(sig.as_str()) {
                for (prop, themed) in props {
                    if !set_field(style, prop, themed) {
                        problems.push(format!("signature {sig} {prop}: set failed"));
                    }
                }
            }
        }
    }

    // bodyBg is the computed page background: it is `--bg` (verified per capture); only touch
    // it when it indeed equals the basic --bg, so a capture that changed background handling
    // reports instead of being silently rewritten.
    if let Some(body_bg) = out.get("bodyBg").and_then(Value::as_str).map(str::to_string)
        && body_bg == normalize(&fx.basic["--bg"]) {
            out["bodyBg"] = Value::String(normalize(&eff["--bg"]));
        }
    if problems.is_empty() {
        Ok(out)
    } else {
        Err(problems)
    }
}

/// Convenience: raw committed-table text + slot-map text -> themed table text for a theme slug.
pub fn themed_text(styles_text: &str, slots_text: &str, theme_name: &str, fx: &ThemeFixtures) -> Result<String, Vec<String>> {
    let styles: Value = serde_json::from_str(styles_text).map_err(|e| vec![format!("styles json: {e}")])?;
    let slots: Value = serde_json::from_str(slots_text).map_err(|e| vec![format!("slots json: {e}")])?;
    let eff = effective_palette(theme_name, fx);
    themed_value(&styles, &slots, &eff, fx).map(|v| serde_json::to_string(&v).expect("serialise"))
}

/// The frame-path holder: the themed StyleTable for the CURRENT theme, rebuilt ONLY when the
/// active theme changes (theme change -> whole scene rebuild, the frame path never re-themes).
pub struct ThemedStyles {
    styles_text: String,
    slots_text: String,
    fx: ThemeFixtures,
    pub theme: String, // the theme slug the current table was built for ("basic" until changed)
    pub table: StyleTable,
    /// The effective palette for the current theme (basic + theme vars, normalized raw values).
    /// Table-external paints (the `.weeknum` badge, `#snapback`) read their CSS colours here —
    /// exactly the vars 1.5.26 resolves for those rules.
    pub palette: std::collections::BTreeMap<String, String>,
    /// Non-fatal notes from the last theme resolution (e.g. unknown theme -> basic).
    pub note: Option<String>,
}

impl ThemedStyles {
    /// Build for the initial theme; `styles_text`/`slots_text` are the committed documents.
    pub fn new(styles_text: String, slots_text: String, fx: ThemeFixtures) -> Result<Self, String> {
        let mut table = StyleTable::parse(&styles_text).map_err(|e| e.to_string())?;
        let palette = effective_palette("basic", &fx);
        table.theme = "basic".to_string();
        table.vars = palette.iter().map(|(k, v)| (k.clone(), normalize(v))).collect();
        Ok(ThemedStyles { styles_text, slots_text, fx, theme: "basic".to_string(), table, palette, note: None })
    }

    /// Switch to `want`; returns true when the table changed (caller must rebuild scenes).
    /// Unknown slugs paint `basic` (the 1.5.26 `:root` fallback) and record a note.
    pub fn ensure(&mut self, want: &str) -> Result<bool, Vec<String>> {
        if self.theme == want {
            return Ok(false);
        }
        let resolved = if theme(want).is_some() { want.to_string() } else { self.note = Some(format!("unknown theme {want:?} -> basic")); "basic".to_string() };
        let text = themed_text(&self.styles_text, &self.slots_text, &resolved, &self.fx)?;
        let mut table = StyleTable::parse(&text).map_err(|e| vec![format!("themed table parse: {e}")])?;
        table.theme = resolved.clone();
        let palette = effective_palette(&resolved, &self.fx);
        table.vars = palette.iter().map(|(k, v)| (k.clone(), normalize(v))).collect();
        self.theme = want.to_string(); // cache on the REQUESTED slug: an unknown slug re-resolves as basic every call but never rebuilds
        self.table = table;
        self.palette = palette;
        Ok(true)
    }
}
