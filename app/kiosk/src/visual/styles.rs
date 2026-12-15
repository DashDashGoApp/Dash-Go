//! S2 — the captured PAINT-STYLE table (fixtures/visual/styles_<WxH>.json).
//!
//! Captured from the real 1.5.26 dashboard in WebKitGTK 2.52.6 (`tools/capture/style_dump.js`,
//! driven by `tools/capture/wk_styles.py` / `capture_styles.sh`) on the BALANCED profile — the
//! 1920x1080 table is the base witness (`html[0]`-rooted) and the compact tier (1024x600) was
//! already balanced — default theme, synthetic payload only. The capture runs twice back to back
//! and refuses a table that is not byte-identical.
//!
//! D52: the native kiosk paints ONE tier, so every shipped table is the Balanced one. The
//! 1920x1080 LITE table is kept only as a test fixture (`fixtures/visual/styles_1920x1080_lite.json`,
//! `html.profile-lite[0]`-rooted) for the gates that prove the pre-flip look; nothing at runtime
//! loads it.
//!
//! Two lookups, one style type:
//! * [`StyleTable::for_owner`] — the V2 owner key (same key the V3 display list uses, see
//!   [`super::substitute::valid_key`]); text runs (`~tN`) and pseudo boxes (`::before`/
//!   `::after`) resolve to their element through [`element_key`].
//! * [`StyleTable::for_signature`] — a stable class signature: tag + sorted class tokens
//!   (state classes such as `today`/`sat`/`sun`/`past` included), plus `::before`/`::after` for
//!   pseudo boxes. Where one class signature carries more than one paint style in 1.5.26 (an
//!   unclassed container, or a per-calendar colour) the capture gives that base a `~<hash>`
//!   variant suffix, so a signature is a TOTAL paint key: every element's signature resolves to
//!   the element's own style (asserted by `tests/visual_styles.rs`).
//!
//! Style values are the computed CSS serialisations a painter needs — colours as CSS strings,
//! gradients as their `background-image` string, border widths/radii/padding in CSS px. A missing
//! key is an ERROR ([`StyleError::Missing`]): a silent default would let a renamed element paint
//! with no background at all.
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::Path;

use serde_json::Value;

/// One element's computed paint style, typed.
#[derive(Debug, Clone, PartialEq)]
pub struct PaintStyle {
    /// The class signature this style is filed under (see the module docs).
    pub sig: String,
    pub tag: String,
    pub classes: Vec<String>,
    pub background_color: String,
    /// Computed `background-image`; `""` when `none` (gradients keep their CSS string).
    pub background_image: String,
    pub color: String,
    pub opacity: f64,
    /// Top, right, bottom, left (CSS px).
    pub border_width: [f64; 4],
    /// FX47: `Cow` — a computed `border-style` is `solid`/`none`/`hidden` and nothing else, so
    /// `style()` hands the sides out as borrowed `'static` strings instead of allocating four.
    pub border_style: [Cow<'static, str>; 4],
    pub border_color: [String; 4],
    /// Top-left, top-right, bottom-right, bottom-left (CSS px).
    pub border_radius: [f64; 4],
    /// Computed `box-shadow`; `""` when `none`.
    pub box_shadow: String,
    pub outline: Outline,
    pub font: FontStyle,
    pub padding: [f64; 4],
    pub visibility: String,
    pub display: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    pub width: f64,
    pub style: String,
    pub color: String,
    pub offset: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FontStyle {
    pub family: String,
    pub size: f64,
    pub weight: String,
    /// FX47: the six keyword-valued fields are `Cow<'static, str>` — a page's `font()` passes
    /// literals, so these are borrowed instead of six `String` allocations per style built. A
    /// computed value (a `line-height` number, an inherited `text-overflow`) is still owned, and
    /// the JSON loader deserialises owned (`Cow::from(String)`).
    pub style: Cow<'static, str>,
    pub letter_spacing: f64,
    pub line_height: Cow<'static, str>,
    pub text_transform: Cow<'static, str>,
    pub text_align: Cow<'static, str>,
    pub white_space: Cow<'static, str>,
    pub text_overflow: Cow<'static, str>,
}

impl FontStyle {
    /// The NUMERIC font weight a run measures and paints at — `font-weight` parsed once, off the
    /// string form the styles carry (`400` when the string is not a number, exactly the
    /// `weight.parse::<u32>().unwrap_or(400)` the painters used to repeat per box and per run).
    ///
    /// FX47 (P9): the parse sat in `push_text`, `Painter::run` and `Painter::centred`, i.e. 2-3
    /// times per painted run per build; it is now a digit-run scan with no `FromStr` machinery and
    /// no allocation, and it answers the same number for every input `parse` accepts (a leading
    /// `+`, padding, overflow or a non-ASCII digit falls through to `parse`, which is what the
    /// `unwrap_or` fallback did).
    pub fn weight_num(&self) -> u32 { weight_num(&self.weight) }
}

/// See [`FontStyle::weight_num`].
pub fn weight_num(w: &str) -> u32 {
    let b = w.as_bytes();
    if !b.is_empty() && b.len() <= 4 && b.iter().all(u8::is_ascii_digit) {
        let mut v = 0u32;
        for &d in b { v = v * 10 + (d - b'0') as u32; }
        return v;
    }
    w.parse::<u32>().unwrap_or(400)
}

#[derive(Debug, Clone, PartialEq)]
pub enum StyleError {
    /// The requested owner key / signature is not in the table.
    Missing { lookup: &'static str, key: String },
    /// The fixture does not have the captured shape (field present but wrong type).
    Bad { field: &'static str, why: String },
}

impl fmt::Display for StyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StyleError::Missing { lookup, key } => {
                write!(f, "no style entry for {lookup} {key:?}")
            }
            StyleError::Bad { field, why } => write!(f, "style table field {field}: {why}"),
        }
    }
}

impl std::error::Error for StyleError {}

/// The loaded table for one viewport.
#[derive(Debug, Clone)]
pub struct StyleTable {
    pub viewport: [u32; 2],
    pub profile: String,
    pub engine: String,
    /// owner key -> style (one entry per rendered element)
    pub elements: HashMap<String, PaintStyle>,
    /// class signature -> style (deduplicated)
    pub signatures: HashMap<String, PaintStyle>,
    pub unique_signatures: usize,
    /// How many base class signatures needed a `~hash` variant (ambiguous paint key).
    pub ambiguous_base_signatures: usize,
    /// Precomputed week-row representative index (`scene_build::rowkeys`), built with the table.
    pub row_index: super::rowindex::RowIndex,
    /// The theme this table was resolved against ("basic" for the committed base table; set by
    /// `ThemedStyles` for themed tables). The week-number badge paint selects its bg/text pair on it.
    pub theme: String,
    /// Resolved theme CSS custom properties (`--dimmer`, `--line-soft`, …) with normalized color
    /// values; empty on the base table (the paint then falls back to the basic palette literals).
    pub vars: BTreeMap<String, String>,
}

impl StyleTable {
    /// Load and type a committed fixture (`fixtures/visual/styles_<WxH>.json`).
    pub fn load(path: &Path) -> Result<Self, StyleError> {
        let text = std::fs::read_to_string(path).map_err(|e| StyleError::Bad {
            field: "file",
            why: format!("{}: {e}", path.display()),
        })?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, StyleError> {
        let v: Value = serde_json::from_str(text).map_err(|e| StyleError::Bad {
            field: "json",
            why: e.to_string(),
        })?;
        let vp = obj(&v, "viewport")?;
        let viewport = [
            num(&vp["w"], "viewport.w")? as u32,
            num(&vp["h"], "viewport.h")? as u32,
        ];
        let mut elements = HashMap::new();
        for e in arr(&v, "elements")?.iter() {
            let style = style_of(e)?;
            let owner = str_of(e, "owner")?;
            elements.insert(owner.to_string(), style);
        }
        let mut signatures = HashMap::new();
        for (k, s) in obj(&v, "signatures")?.as_object().expect("checked object") {
            signatures.insert(k.clone(), style_of(s)?);
        }
        Ok(StyleTable {
            viewport,
            profile: str_of(&v, "profile")?.to_string(),
            engine: str_of(&v, "engine")?.to_string(),
            unique_signatures: signatures.len(),
            ambiguous_base_signatures: num(&v["ambiguousBaseSignatures"], "ambiguousBaseSignatures")?
                as usize,
            row_index: super::rowindex::RowIndex::build(&elements),
            elements,
            signatures,
            theme: "basic".into(),
            vars: BTreeMap::new(),
        })
    }

    /// Style of the element that owns `owner` (a V3 display-list owner key: `~tN` and
    /// `::before`/`::after` suffixes resolve to their element). An EXACT entry wins first: the
    /// style table carries the dashboard's fade pseudo-elements as their own rows (the calendar
    /// `::after` in both tiers — `calendar.css:207`; lite agenda/`#wx14` `::after` —
    /// `lite-dashboard.css:32-49`), and that exact style is precisely what distinguishes WebKit's
    /// fade mechanism from the element's own (transparent) background. See `scene_build::fades`.
    pub fn for_owner(&self, owner: &str) -> Result<&PaintStyle, StyleError> {
        if let Some(s) = self.elements.get(owner) {
            return Ok(s);
        }
        let key = element_key(owner);
        self.elements.get(key).ok_or_else(|| StyleError::Missing {
            lookup: "owner key",
            key: key.to_string(),
        })
    }

    /// Style of a class signature or, when that signature was ambiguous, of its first `~hash`
    /// variant. A signature goes ambiguous when the same tag+class set paints differently in one
    /// capture (`styles_1920x1080.json` files `span.dow-full` only as `span.dow-full~27d24a38` /
    /// `~50007d7e` / `~929467ba`, because Sunday/Saturday carry their own colour); the plain key is
    /// then ABSENT and a bare `for_signature` lookup fails even though the element paints.
    pub fn for_signature_family(&self, sig: &str) -> Result<&PaintStyle, StyleError> {
        if let Some(s) = self.signatures.get(sig) {
            return Ok(s);
        }
        let prefix = format!("{sig}~");
        let mut hits: Vec<&PaintStyle> = self
            .signatures
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(_, s)| s)
            .collect();
        hits.sort_by(|a, b| a.sig.cmp(&b.sig));
        hits.first().copied().ok_or_else(|| StyleError::Missing {
            lookup: "class signature family",
            key: sig.to_string(),
        })
    }

    /// Style of a class signature (see the module docs).
    pub fn for_signature(&self, sig: &str) -> Result<&PaintStyle, StyleError> {
        self.signatures
            .get(sig)
            .ok_or_else(|| StyleError::Missing { lookup: "class signature", key: sig.to_string() })
    }

    pub fn len(&self) -> usize {
        self.elements.len()
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }
}

/// Strip a display-list owner key to its element: `…>div.ev[0]~t1` -> `…>div.ev[0]`,
/// `…>div#pop[0]::after` -> `…>div#pop[0]`, `…>div.agev[1]~e1f2` -> `…>div.agev[1]`.
///
/// The `~e<hex>` suffix is the event uid a chip/agenda row carries (`scene_build::evuid`): a data
/// attribute, not part of the element, so a style lookup over a marked key resolves exactly.
pub fn element_key(owner: &str) -> &str {
    let mut k = owner;
    for p in ["::before", "::after"] {
        if let Some(s) = k.strip_suffix(p) {
            k = s;
        }
    }
    if let Some(i) = k.rfind("~t")
        && i > 0 && k[i + 2..].chars().all(|c| c.is_ascii_digit()) && !k[i + 2..].is_empty() {
            k = &k[..i];
        }
    if let Some(i) = k.rfind("~e") {
        let hex = &k[i + 2..];
        if i > 0 && hex.len().is_multiple_of(2) && !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            k = &k[..i];
        }
    }
    k
}

fn style_of(v: &Value) -> Result<PaintStyle, StyleError> {
    Ok(PaintStyle {
        sig: str_of(v, "sig")?.to_string(),
        tag: str_of(v, "tag")?.to_string(),
        classes: arr(v, "classes")?
            .iter()
            .map(|c| c.as_str().unwrap_or("").to_string())
            .collect(),
        background_color: str_of(v, "bg")?.to_string(),
        background_image: str_of(v, "bgi")?.to_string(),
        color: str_of(v, "color")?.to_string(),
        opacity: num(&v["op"], "op")?,
        border_width: quad(v, "bw")?,
        border_style: quad_cow(v, "bst")?,
        border_color: quad_str(v, "bc")?,
        border_radius: quad(v, "rad")?,
        box_shadow: str_of(v, "sh")?.to_string(),
        outline: Outline {
            width: num(&v["out"][0], "out[0]")?,
            style: str_at(&v["out"][1], "out[1]")?,
            color: str_at(&v["out"][2], "out[2]")?,
            offset: num(&v["out"][3], "out[3]")?,
        },
        font: FontStyle {
            family: str_of(v, "ff")?.to_string(),
            size: num(&v["fs"], "fs")?,
            weight: str_of(v, "fw")?.to_string(),
            style: Cow::Owned(str_of(v, "fst")?.to_string()),
            letter_spacing: num(&v["ls"], "ls")?,
            line_height: Cow::Owned(str_of(v, "lh")?.to_string()),
            text_transform: Cow::Owned(str_of(v, "ttf")?.to_string()),
            text_align: Cow::Owned(str_of(v, "ta")?.to_string()),
            white_space: Cow::Owned(str_of(v, "ws")?.to_string()),
            text_overflow: Cow::Owned(str_of(v, "tov")?.to_string()),
        },
        padding: quad(v, "pad")?,
        visibility: str_of(v, "vis")?.to_string(),
        display: str_of(v, "disp")?.to_string(),
    })
}

fn obj<'a>(v: &'a Value, field: &'static str) -> Result<&'a Value, StyleError> {
    v.get(field)
        .filter(|x| x.is_object())
        .ok_or_else(|| StyleError::Bad { field, why: "not an object".into() })
}

fn arr<'a>(v: &'a Value, field: &'static str) -> Result<&'a Vec<Value>, StyleError> {
    v.get(field)
        .and_then(|x| x.as_array())
        .ok_or_else(|| StyleError::Bad { field, why: "not an array".into() })
}

fn str_of<'a>(v: &'a Value, field: &'static str) -> Result<&'a str, StyleError> {
    v.get(field)
        .and_then(|x| x.as_str())
        .ok_or_else(|| StyleError::Bad { field, why: "not a string".into() })
}

fn str_at(v: &Value, field: &'static str) -> Result<String, StyleError> {
    v.as_str()
        .map(str::to_string)
        .ok_or_else(|| StyleError::Bad { field, why: "not a string".into() })
}

fn num(v: &Value, field: &'static str) -> Result<f64, StyleError> {
    v.as_f64()
        .ok_or_else(|| StyleError::Bad { field, why: "not a number".into() })
}

fn quad(v: &Value, field: &'static str) -> Result<[f64; 4], StyleError> {
    let a = arr(v, field)?;
    if a.len() != 4 {
        return Err(StyleError::Bad { field, why: format!("{} sides", a.len()) });
    }
    Ok([
        num(&a[0], field)?,
        num(&a[1], field)?,
        num(&a[2], field)?,
        num(&a[3], field)?,
    ])
}

fn quad_str(v: &Value, field: &'static str) -> Result<[String; 4], StyleError> {
    let a = arr(v, field)?;
    if a.len() != 4 {
        return Err(StyleError::Bad { field, why: format!("{} sides", a.len()) });
    }
    Ok([
        str_at(&a[0], field)?,
        str_at(&a[1], field)?,
        str_at(&a[2], field)?,
        str_at(&a[3], field)?,
    ])
}

/// FX47: the `Cow<'static, str>` form of [`quad_str`] (`border-style`). The JSON load path stays
/// intact — a captured value is owned, `Cow::from(String)`.
fn quad_cow(v: &Value, field: &'static str) -> Result<[Cow<'static, str>; 4], StyleError> {
    let s = quad_str(v, field)?;
    Ok(s.map(Cow::from))
}
