//! F4b — `/api/event-map-img` answers `image/svg+xml`: an SVG COMPOSITE of raster tiles plus the
//! marker group, which WebKit painted as an `<img>` (the kiosk's path only ever decoded PNG, so the
//! event popup said "Standard map unavailable" on the dev device). This module is the kiosk's
//! replacement for the browser: a STRICT reader for exactly THIS server's grammar
//! (`app/internal/maps/maps_render.go`, `maps_export.go`), never a general SVG engine.
//!
//! Accepted (and nothing else):
//! * `<svg xmlns="http://www.w3.org/2000/svg" width="W" height="H" viewBox="0 0 W H">`
//! * `<rect width="100%" height="100%" fill="#rrggbb"/>` — once, the background;
//! * `<image x=".." y=".." width=".." height=".." href="data:<mime>;base64,<b64>"/>` — n times, in
//!   paint order (a tile is 256x256 at a fractional, often negative offset; the ArcGIS export's
//!   labels layer is W x H);
//! * `<g aria-hidden="true">` holding exactly the marker's four primitives in order — `<ellipse>`,
//!   `<path>`, `<path>`, `<circle>` — attributes drawn from the server's own set (see [`Prim`]);
//! * `</svg>`, then nothing but whitespace.
//!
//! Everything else is REJECTED as a whole document: an unknown element, attribute, colour form
//! (only `#rrggbb`), path command (only `M`/`C`/`Z`), a `viewBox` that disagrees with the declared
//! size, a scaled image, a non-PNG still image. The caller turns that into the existing
//! `"<Style> map unavailable"` state, so a server grammar change degrades to today's behaviour
//! instead of painting something wrong.
//!
//! Raster PNG answers stay on the old path: [`decode`] sniffs the body (PNG magic vs. a leading
//! `<`) and hands PNG through [`Pixmap::decode_png`], so `renderStaticProvider`'s
//! `staticmap.openstreetmap.de` PNG still works.
use crate::render::util::b64_decode;

/// One `data:` tile of the composite, base64 already decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Lowercased (`image/png`, `image/jpeg`, `image/webp`).
    pub mime: String,
    pub data: Vec<u8>,
}

/// One path command of a marker `d` (`M`/`C`/`Z` only — the pin is two cubics).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Move(f32, f32),
    Cubic([f32; 6]),
    Close,
}

/// A marker primitive: exactly the four the server emits.
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    Ellipse { cx: f32, cy: f32, rx: f32, ry: f32, fill: [u8; 3], opacity: f32 },
    /// `stroke` = (colour, stroke-opacity); `opacity` is the ELEMENT opacity (a group layer).
    Path { cmds: Vec<Cmd>, fill: [u8; 3], stroke: [u8; 3], stroke_opacity: f32, width: f32, round_join: bool, opacity: f32 },
    Circle { cx: f32, cy: f32, r: f32, fill: [u8; 3], stroke: [u8; 3], stroke_opacity: f32, width: f32 },
}

/// A parsed document: the canvas, its background and the ordered paint list.
#[derive(Debug, Clone, PartialEq)]
pub struct Doc {
    pub w: u32,
    pub h: u32,
    pub bg: [u8; 3],
    pub tiles: Vec<Tile>,
    pub marker: Vec<Prim>,
}

/// `<tag attrs...>` as the lexer hands it over.
struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    close: bool,
    empty: bool,
}

/// Lex every tag of the document. Text content may only be whitespace in this grammar, and a
/// comment / doctype / processing instruction is refused outright.
fn lex(s: &str) -> Result<Vec<Tag<'_>>, String> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
        if i >= b.len() { break; }
        if b[i] != b'<' { return Err(format!("text content at byte {i}")); }
        i += 1;
        if i < b.len() && (b[i] == b'!' || b[i] == b'?') { return Err("comment/doctype/PI".into()); }
        let close = i < b.len() && b[i] == b'/';
        if close { i += 1; }
        let ns = i;
        while i < b.len() && name_byte(b[i]) { i += 1; }
        if i == ns { return Err(format!("empty element name at byte {ns}")); }
        let name = &s[ns..i];
        let mut attrs: Vec<(&str, &str)> = Vec::new();
        let mut empty = false;
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
            if i >= b.len() { return Err(format!("unterminated <{name}>")); }
            if b[i] == b'>' { i += 1; break; }
            if b[i] == b'/' {
                i += 1;
                if i >= b.len() || b[i] != b'>' { return Err(format!("bad self-close in <{name}>")); }
                i += 1;
                empty = true;
                break;
            }
            let an = i;
            while i < b.len() && name_byte(b[i]) { i += 1; }
            if i == an { return Err(format!("bad attribute in <{name}>")); }
            let aname = &s[an..i];
            while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
            if i >= b.len() || b[i] != b'=' { return Err(format!("attribute {aname} has no value")); }
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
            if i >= b.len() || (b[i] != b'"' && b[i] != b'\'') { return Err(format!("attribute {aname} is not quoted")); }
            let q = b[i];
            i += 1;
            let vs = i;
            while i < b.len() && b[i] != q { i += 1; }
            if i >= b.len() { return Err(format!("unterminated value of {aname}")); }
            let val = &s[vs..i];
            i += 1;
            if attrs.iter().any(|(k, _)| *k == aname) { return Err(format!("duplicate attribute {aname}")); }
            attrs.push((aname, val));
        }
        if close && (!attrs.is_empty() || empty) { return Err(format!("attributes on </{name}>")); }
        out.push(Tag { name, attrs, close, empty });
    }
    Ok(out)
}

fn name_byte(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b':' }

/// The document. See the module doc for the grammar this accepts.
pub fn parse(s: &str) -> Result<Doc, String> {
    let tags = lex(s)?;
    let mut i = 0;
    let root = tags.first().ok_or("empty document")?;
    if root.close || root.name != "svg" || root.empty { return Err("root is not <svg>".into()); }
    let (w, h) = root_size(root)?;
    i += 1;
    let mut bg: Option<[u8; 3]> = None;
    let mut tiles: Vec<Tile> = Vec::new();
    let mut marker: Option<Vec<Prim>> = None;
    while i < tags.len() {
        let t = &tags[i];
        match (t.close, t.name) {
            (true, "svg") => {
                i += 1;
                if i != tags.len() { return Err("content after </svg>".into()); }
            }
            (false, "rect") => {
                if bg.is_some() { return Err("a second <rect>".into()); }
                bg = Some(bg_rect(t)?);
                i += 1;
            }
            (false, "image") => { tiles.push(image(t)?); i += 1; }
            (false, "g") => {
                if marker.is_some() { return Err("a second marker group".into()); }
                let (prims, next) = group(&tags, i)?;
                marker = Some(prims);
                i = next;
            }
            _ => return Err(format!("unexpected <{}>", t.name)),
        }
    }
    let bg = bg.ok_or("no background <rect>")?;
    Ok(Doc { w, h, bg, tiles, marker: marker.unwrap_or_default() })
}

fn root_size(t: &Tag<'_>) -> Result<(u32, u32), String> {
    let (mut w, mut h, mut vb, mut x) = (None, None, None, None);
    for (k, v) in &t.attrs {
        match *k {
            "xmlns" => x = Some(*v),
            "width" => w = Some(int_of(v)?),
            "height" => h = Some(int_of(v)?),
            "viewBox" => vb = Some(*v),
            _ => return Err(format!("<svg> attribute {k}")),
        }
    }
    if x != Some("http://www.w3.org/2000/svg") { return Err("<svg> xmlns is not the SVG namespace".into()); }
    let (w, h) = (w.ok_or("<svg> has no width")?, h.ok_or("<svg> has no height")?);
    if w == 0 || h == 0 { return Err("<svg> has a zero dimension".into()); }
    let want = format!("0 0 {w} {h}");
    if vb != Some(want.as_str()) { return Err("<svg> viewBox disagrees with its size".into()); }
    Ok((w, h))
}

fn bg_rect(t: &Tag<'_>) -> Result<[u8; 3], String> {
    let (mut w, mut h, mut fill) = (None, None, None);
    for (k, v) in &t.attrs {
        match *k {
            "width" => w = Some(*v),
            "height" => h = Some(*v),
            "fill" => fill = Some(*v),
            _ => return Err(format!("<rect> attribute {k}")),
        }
    }
    if w != Some("100%") || h != Some("100%") { return Err("<rect> is not the full-canvas background".into()); }
    hex(fill.ok_or("<rect> has no fill")?)
}

fn image(t: &Tag<'_>) -> Result<Tile, String> {
    if !t.empty { return Err("<image> is not self-closing".into()); }
    let (mut x, mut y, mut w, mut h, mut href) = (None, None, None, None, None);
    for (k, v) in &t.attrs {
        match *k {
            "x" => x = Some(num(v)?),
            "y" => y = Some(num(v)?),
            "width" => w = Some(num(v)?),
            "height" => h = Some(num(v)?),
            "href" => href = Some(*v),
            _ => return Err(format!("<image> attribute {k}")),
        }
    }
    let href = href.ok_or("<image> has no href")?;
    let rest = href.strip_prefix("data:").ok_or("<image> href is not a data: URI")?;
    let (mime, payload) = rest.split_once(";base64,").ok_or("<image> href is not base64")?;
    let mime = mime.to_ascii_lowercase();
    if !matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/webp") {
        return Err(format!("<image> mime {mime}"));
    }
    Ok(Tile {
        x: x.ok_or("<image> has no x")?,
        y: y.ok_or("<image> has no y")?,
        w: w.ok_or("<image> has no width")?,
        h: h.ok_or("<image> has no height")?,
        mime,
        data: b64_decode(payload),
    })
}

/// The marker group: `<g aria-hidden>` + exactly ellipse, path, path, circle, then `</g>`.
/// Returns the primitives and the index just past `</g>`.
fn group(tags: &[Tag<'_>], at: usize) -> Result<(Vec<Prim>, usize), String> {
    let g = &tags[at];
    if g.empty { return Err("the marker group is self-closing".into()); }
    for (k, v) in &g.attrs {
        if *k != "aria-hidden" || *v != "true" { return Err(format!("<g> attribute {k}=\"{v}\"")); }
    }
    let kinds = ["ellipse", "path", "path", "circle"];
    let mut prims = Vec::with_capacity(4);
    let mut i = at + 1;
    for (n, want) in kinds.iter().enumerate() {
        let t = tags.get(i).ok_or("the marker group is truncated")?;
        if t.close || t.name != *want { return Err(format!("marker primitive {n} is not <{want}>", )); }
        prims.push(prim(t, n)?);
        i += 1;
    }
    match tags.get(i) {
        Some(t) if t.close && t.name == "g" => Ok((prims, i + 1)),
        _ => Err("the marker group does not close after its four primitives".into()),
    }
}

fn prim(t: &Tag<'_>, n: usize) -> Result<Prim, String> {
    let allowed: &[&str] = match n {
        0 => &["cx", "cy", "rx", "ry", "fill", "opacity"],
        1 | 2 => &["d", "fill", "stroke", "stroke-opacity", "stroke-width", "stroke-linejoin", "opacity"],
        _ => &["cx", "cy", "r", "fill", "stroke", "stroke-opacity", "stroke-width"],
    };
    for (k, _) in &t.attrs {
        if !allowed.contains(k) { return Err(format!("<{}> attribute {k}", t.name)); }
    }
    let get = |k: &str| t.attrs.iter().find(|(a, _)| *a == k).map(|(_, v)| *v);
    let need = |k: &str| get(k).ok_or_else(|| format!("<{}> has no {k}", t.name));
    match n {
        0 => Ok(Prim::Ellipse {
            cx: num(need("cx")?)?, cy: num(need("cy")?)?, rx: num(need("rx")?)?, ry: num(need("ry")?)?,
            fill: hex(need("fill")?)?, opacity: opt_num(get("opacity"))?.unwrap_or(1.0),
        }),
        1 | 2 => {
            let join = match get("stroke-linejoin") {
                None => false,
                Some("round") => true,
                Some(v) => return Err(format!("<path> stroke-linejoin {v}")),
            };
            Ok(Prim::Path {
                cmds: path_d(need("d")?)?,
                fill: hex(need("fill")?)?,
                stroke: hex(need("stroke")?)?,
                stroke_opacity: opt_num(get("stroke-opacity"))?.unwrap_or(1.0),
                width: num(need("stroke-width")?)?,
                round_join: join,
                opacity: opt_num(get("opacity"))?.unwrap_or(1.0),
            })
        }
        _ => Ok(Prim::Circle {
            cx: num(need("cx")?)?, cy: num(need("cy")?)?, r: num(need("r")?)?,
            fill: hex(need("fill")?)?, stroke: hex(need("stroke")?)?,
            stroke_opacity: opt_num(get("stroke-opacity"))?.unwrap_or(1.0),
            width: num(need("stroke-width")?)?,
        }),
    }
}

enum Tk { Cmd(char), Num(f32) }

/// `d` in exactly the shape `markerSVG` emits: `M x y` then one or more `C` (six numbers) and a
/// closing `Z`. Any other command letter is refused — the pin needs no general path support.
fn path_d(d: &str) -> Result<Vec<Cmd>, String> {
    let b = d.as_bytes();
    let mut i = 0;
    let mut toks: Vec<Tk> = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() || c == b',' { i += 1; continue; }
        if c.is_ascii_alphabetic() { toks.push(Tk::Cmd(c as char)); i += 1; continue; }
        let st = i;
        if c == b'-' || c == b'+' { i += 1; }
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') { i += 1; }
        if i == st { return Err(format!("bad path number in {d:?}")); }
        let v: f32 = d[st..i].parse().map_err(|_| format!("bad path number {:?}", &d[st..i]))?;
        if !v.is_finite() { return Err("non-finite path number".into()); }
        toks.push(Tk::Num(v));
    }
    fn nums(toks: &[Tk], k: &mut usize, n: usize) -> Result<Vec<f32>, String> {
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            match toks.get(*k) { Some(Tk::Num(x)) => { v.push(*x); *k += 1; } _ => return Err("path is short of numbers".into()) }
        }
        Ok(v)
    }
    let mut k = 0;
    let mut out = Vec::new();
    match toks.get(k) { Some(Tk::Cmd('M')) => k += 1, _ => return Err(format!("{d:?} does not start with M")) }
    let m = nums(&toks, &mut k, 2)?;
    out.push(Cmd::Move(m[0], m[1]));
    loop {
        match toks.get(k) {
            Some(Tk::Cmd('C')) => {
                k += 1;
                let v = nums(&toks, &mut k, 6)?;
                out.push(Cmd::Cubic([v[0], v[1], v[2], v[3], v[4], v[5]]));
            }
            Some(Tk::Cmd('Z')) => { k += 1; out.push(Cmd::Close); break; }
            Some(Tk::Cmd(c)) => return Err(format!("path command {c}")),
            Some(Tk::Num(_)) => return Err(format!("{d:?} has a number outside a command")),
            None => return Err(format!("{d:?} does not close with Z")),
        }
    }
    if out.len() < 3 { return Err(format!("{d:?} has no cubic")); }
    if k != toks.len() { return Err(format!("{d:?} has content after Z")); }
    Ok(out)
}

fn int_of(v: &str) -> Result<u32, String> {
    v.parse::<u32>().map_err(|_| format!("not a pixel size: {v:?}"))
}

fn num(v: &str) -> Result<f32, String> {
    let x: f32 = v.parse().map_err(|_| format!("not a number: {v:?}"))?;
    if !x.is_finite() { return Err(format!("non-finite number {v:?}")); }
    Ok(x)
}

fn opt_num(v: Option<&str>) -> Result<Option<f32>, String> {
    match v { Some(s) => Ok(Some(num(s)?)), None => Ok(None) }
}

/// `#rrggbb` only: the server emits six-digit hex and nothing else, so `rgb()`, names and the
/// three-digit short form are all refused rather than half-supported.
fn hex(v: &str) -> Result<[u8; 3], String> {
    let h = v.strip_prefix('#').ok_or_else(|| format!("colour {v:?} is not #rrggbb"))?;
    if h.len() != 6 || !h.bytes().all(|c| c.is_ascii_hexdigit()) { return Err(format!("colour {v:?} is not #rrggbb")); }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| format!("colour {v:?}"));
    Ok([b(0)?, b(2)?, b(4)?])
}

/// A body is the composite when it starts (after whitespace) with `<`; a PNG keeps its own path.
pub fn is_svg(body: &[u8]) -> bool {
    body.iter().find(|c| !c.is_ascii_whitespace()).map(|c| *c == b'<').unwrap_or(false)
}

pub use super::svgmap_paint::decode;
