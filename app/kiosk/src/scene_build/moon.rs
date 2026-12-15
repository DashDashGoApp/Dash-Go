//! The message lane's moon-phase disc: 1.5.26's local phase math + its inline SVG.
//!
//! Source `app/ui/js/weather-moon.js`: `moonSVG()` (`:4-6`, phase from `Date.now()`),
//! `moonPhaseAt(nowMs)` (`:8-13`) and `moonPhaseSVG(phase)` (`:15-157`). Every number below is the
//! JS expression transcribed as written (same order of operations); `f(v,d)` is `toFixed(d)`.
//! Rust rounds half-to-even on an exact tie where JS rounds half-up; a tie needs a value exactly
//! representable one digit past `d`, so the two agree on everything these formulas produce —
//! `tests/icon_svg.rs` pins the phase and the disc's numbers against the JS run under node.
//!
//! The disc is a 32x32 viewBox painted at the `.moon` font size (84 px in the captures,
//! `sidebar-weather-messages.css:107`): `<svg viewBox="0 0 32 32" width="84" height="84">`.

use std::f64::consts::PI;

/// `moonPhaseAt` (`weather-moon.js:8-13`): 0 = new, 0.25 = first quarter, 0.5 = full, 0.75 = last.
pub fn phase_at(now_ms: f64) -> f64 {
    const LP: f64 = 2551443.0;
    const NEW_MOON_REF: f64 = 592500.0;
    // JS falls back to the wall clock for a non-finite input (`:10`); the builder never passes
    // one, and 0 keeps the result deterministic instead of reading the host clock here.
    let now = if now_ms.is_finite() { now_ms / 1000.0 } else { 0.0 };
    (((now - NEW_MOON_REF) % LP + LP) % LP) / LP
}

/// JS `${number}` (template interpolation): shortest round-trip printing; `-0` prints `0`.
fn n(v: f64) -> String {
    if v == 0.0 { "0".to_string() } else { format!("{v}") }
}

/// `toFixed(d)`.
fn f(v: f64, d: usize) -> String {
    let s = format!("{:.*}", d, v);
    if s.starts_with('-') && s[1..].bytes().all(|b| b == b'0' || b == b'.') { s[1..].to_string() } else { s }
}

/// The star field's LCG: JS `(seed*1664525+1013904223)&0x7fffffff` — the product is an exact
/// double, `&` coerces through ToInt32 (mod 2^32), then the mask keeps the low 31 bits.
fn lcg(seed: &mut i64) -> i64 {
    let t = (*seed as f64 * 1664525.0 + 1013904223.0) as i64;
    *seed = t & 0x7fff_ffff; // exact in f64: seed < 2^31 -> product < 2^53
    *seed
}

/// The geometry every helper reads (`moonPhaseSVG`'s locals, `:17-27`).
struct Geo {
    p: f64,
    r: f64,
    cx: f64,
    cy: f64,
    light_side: f64,
    detail_relief: f64,
    earthshine_opacity: f64,
    earth_detail_opacity: f64,
    terminator_opacity: f64,
    lx: f64,
    ly: f64,
    lz: f64,
}

impl Geo {
    fn new(p: f64) -> Geo {
        let (size, cx, cy) = (32.0, 16.0, 16.0);
        let r = size * 0.44;
        let illumination = (1.0 - (2.0 * PI * p).cos()) / 2.0;
        let detail_relief = 0.44 + 0.56 * (PI * p).cos().abs();
        let light_side = if p > 0.5 { -1.0 } else { 1.0 };
        let light_reach = (PI * p).cos().abs();
        Geo {
            p, r, cx, cy, light_side, detail_relief,
            earthshine_opacity: 0.050 + 0.090 * (1.0 - illumination),
            earth_detail_opacity: 0.42 + 0.28 * (1.0 - illumination),
            terminator_opacity: 0.06 + 0.13 * (1.0 - illumination).sqrt(),
            lx: cx + light_side * r * 0.55 * light_reach,
            ly: cy - r * (0.28 + 0.17 * detail_relief),
            lz: r * (1.35 + 0.65 * detail_relief),
        }
    }

    fn rx(&self) -> f64 { ((2.0 * PI * self.p).cos().abs() * self.r).max(0.01) }
    fn wax(&self) -> bool { self.p < 0.5 }
    fn i_s(&self) -> i32 {
        if self.wax() {
            if self.p < 0.25 { 0 } else { 1 }
        } else if self.p > 0.75 { 1 } else { 0 }
    }

    /// `litClip()` (`:29-35`).
    fn lit_clip(&self) -> String {
        let (p, cx, cy, r) = (self.p, self.cx, self.cy, self.r);
        if p <= 0.0001 || p >= 0.9999 {
            return format!("<circle cx=\"{}\" cy=\"{}\" r=\"0.01\"/>", n(cx), n(cy));
        }
        if (p - 0.5).abs() < 0.0001 {
            return format!("<circle cx=\"{}\" cy=\"{}\" r=\"{}\"/>", n(cx), n(cy), n(r));
        }
        let (top, bot) = (cy - r, cy + r);
        let o_s = if self.wax() { 1 } else { 0 };
        format!(
            "<path d=\"M{},{} A{},{} 0 0,{} {},{} A{},{} 0 0,{} {},{} Z\"/>",
            n(cx), n(top), n(r), n(r), o_s, n(cx), n(bot),
            n(self.rx()), n(r), self.i_s(), n(cx), n(top)
        )
    }

    /// `terminatorPath()` (`:36-41`).
    fn terminator(&self) -> String {
        let (p, cx, cy, r) = (self.p, self.cx, self.cy, self.r);
        if p <= 0.0001 || p >= 0.9999 || (p - 0.5).abs() < 0.0001 { return String::new(); }
        format!(
            "M{},{} A{},{} 0 0,{} {},{}",
            n(cx), n(cy + r), n(self.rx()), n(r), self.i_s(), n(cx), n(cy - r)
        )
    }

    /// `mp(pts)` (`:43-45`): a closed polygon in disc-relative units.
    fn poly(&self, pts: &[(f64, f64)]) -> String {
        let body: Vec<String> = pts.iter().enumerate()
            .map(|(i, &(x, y))| format!("{}{},{}", if i == 0 { "M" } else { "L" }, f(self.cx + x * self.r, 2), f(self.cy + y * self.r, 2)))
            .collect();
        body.join(" ") + " Z"
    }

    /// `crater(x,y,cr,depth)` (`:57-66`).
    fn crater(&self, x: f64, y: f64, cr: f64, depth: f64) -> String {
        let contrast = depth * self.detail_relief;
        let px = f(self.cx + x * self.r, 2);
        let py = f(self.cy + y * self.r, 2);
        let crs = cr * self.r;
        let (pf, pzf): (f64, f64) = (px.parse().unwrap(), py.parse().unwrap());
        let sdx7 = self.light_side * crs * 0.55 * 0.7;
        let sdy7 = crs * 0.30 * 0.7;
        let mut s = String::new();
        s += &format!("<circle cx=\"{px}\" cy=\"{py}\" r=\"{}\" fill=\"#d8d6c8\" fill-opacity=\"{}\"/>", f(crs * 1.22, 2), f(contrast * 0.55, 2));
        s += &format!("<circle cx=\"{px}\" cy=\"{py}\" r=\"{}\" fill=\"#b0ae9e\" fill-opacity=\"{}\"/>", f(crs * 1.06, 2), f(contrast * 0.40, 2));
        s += &format!("<circle cx=\"{px}\" cy=\"{py}\" r=\"{}\" fill=\"#181610\" fill-opacity=\"{}\"/>", f(crs, 2), f(contrast * 0.82, 2));
        s += &format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"#08060a\" fill-opacity=\"{}\"/>",
            f(pf + sdx7, 2), f(pzf + sdy7, 2), f(crs * 0.78, 2), f(crs * 0.52, 2), f(contrast * 0.70, 2)
        );
        s += &format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"#f0eedc\" fill-opacity=\"{}\"/>",
            f(pf - self.light_side * crs * 0.28, 2), f(pzf - crs * 0.22, 2), f(crs * 0.22, 2), f(crs * 0.16, 2), f(contrast * 0.68, 2)
        );
        s
    }
}

/// `rays(x,y,cr,len,n,alpha)` (`:68-78`): a fan of tapered spikes out of a bright crater.
fn rays(g: &Geo, uid: &str, x: f64, y: f64, cr: f64, len: f64, n: u32, alpha: f64) -> String {
    let (rx2, ry2) = (g.cx + x * g.r, g.cy + y * g.r);
    let sp = 0.020;
    let mut out = String::new();
    for i in 0..n {
        let ang = (i as f64 / n as f64) * PI * 2.0 + i as f64 * 0.31;
        let rlen = cr * g.r + len * g.r * (0.5 + ((i * 7) % 10) as f64 / 10.0);
        let (ex, ey) = (rx2 + ang.cos() * rlen, ry2 + ang.sin() * rlen);
        let p1x = f(rx2 + (ang + sp).cos() * cr * g.r, 2);
        let p1y = f(ry2 + (ang + sp).sin() * cr * g.r, 2);
        let p2x = f(rx2 + (ang - sp).cos() * cr * g.r, 2);
        let p2y = f(ry2 + (ang - sp).sin() * cr * g.r, 2);
        out += &format!(
            "<path d=\"M{p1x},{p1y} L{},{} L{p2x},{p2y} Z\" fill=\"url(#ray{uid})\" fill-opacity=\"{}\"/>",
            f(ex, 2), f(ey, 2), f(alpha * (0.54 + 0.46 * g.detail_relief), 3)
        );
    }
    out
}

/// `moonPhaseSVG(phase)` (`:15-157`), painted at `size` px.
pub fn svg(phase: f64, size: f32) -> String {
    with_uid(phase, size, None)
}

/// The disc's PAINTED signature — the same document with the `mp<phase>` id namespace
/// normalized. `uid` only names the clip/mask/gradient ids (every `url(#…)` reference carries
/// the same suffix), so it never reaches a pixel; the phase's formatted coordinates do. A
/// fingerprint over this string therefore moves exactly when the raster would.
pub fn sig(phase: f64, size: f32) -> String {
    with_uid(phase, size, Some("mp"))
}

fn with_uid(phase: f64, size: f32, uid: Option<&str>) -> String {
    let raw = if phase.is_finite() { phase } else { 0.0 };
    let p = ((raw % 1.0) + 1.0) % 1.0;
    let g = Geo::new(p);
    let uid = uid.map_or_else(|| format!("mp{}", (p * 10000.0).round() as i64), str::to_string);
    let (cx, cy, r) = (g.cx, g.cy, g.r);
    let lit = g.lit_clip();
    let terminator = g.terminator();

    // Maria (`:46-54`), scaled by detail relief (`:80`).
    const MARIA: [(&[(f64, f64)], &str, f64); 7] = [
        (&[(-0.05, -0.55), (-0.25, -0.48), (-0.42, -0.30), (-0.45, -0.08), (-0.32, 0.04), (-0.10, -0.02), (0.05, -0.15), (0.10, -0.35), (0.02, -0.52)], "#2e2c24", 0.50),
        (&[(0.10, -0.12), (0.20, -0.28), (0.38, -0.28), (0.45, -0.10), (0.35, 0.05), (0.14, 0.05)], "#323028", 0.44),
        (&[(0.08, 0.02), (0.24, -0.02), (0.40, 0.10), (0.38, 0.26), (0.20, 0.28), (0.06, 0.18)], "#302e26", 0.40),
        (&[(0.52, -0.12), (0.62, -0.20), (0.70, -0.10), (0.66, 0.06), (0.54, 0.08)], "#2c2a22", 0.48),
        (&[(-0.08, 0.22), (-0.28, 0.20), (-0.40, 0.36), (-0.28, 0.50), (-0.06, 0.42), (0.06, 0.30)], "#302e26", 0.42),
        (&[(0.20, 0.30), (0.42, 0.24), (0.50, 0.42), (0.36, 0.54), (0.16, 0.50)], "#2e2c24", 0.38),
        (&[(-0.44, -0.24), (-0.60, -0.10), (-0.66, 0.10), (-0.60, 0.30), (-0.44, 0.36), (-0.30, 0.22), (-0.28, 0.02), (-0.36, -0.12)], "#2a2820", 0.36),
    ];
    let maria: String = MARIA.iter()
        .map(|(pts, fill, op)| format!("<path d=\"{}\" fill=\"{fill}\" fill-opacity=\"{}\"/>", g.poly(pts), f(op * (0.78 + 0.22 * g.detail_relief), 3)))
        .collect();

    // The crater field (`:81-95`).
    const CRATERS: [(f64, f64, f64, f64); 15] = [
        (-0.22, -0.36, 0.105, 1.0), (0.06, 0.50, 0.092, 1.0), (-0.52, 0.18, 0.085, 0.92),
        (0.44, -0.28, 0.072, 0.88), (0.14, -0.54, 0.062, 0.82), (-0.08, 0.18, 0.052, 0.78),
        (0.56, 0.12, 0.050, 0.80), (-0.38, -0.12, 0.044, 0.74), (0.30, 0.42, 0.042, 0.74),
        (-0.16, 0.56, 0.038, 0.70), (0.60, -0.46, 0.034, 0.66), (-0.60, -0.40, 0.040, 0.68),
        (0.28, -0.18, 0.036, 0.65), (-0.34, 0.44, 0.034, 0.65), (0.50, -0.52, 0.030, 0.62),
    ];
    let crater_terrain: String = CRATERS.iter().map(|&(x, y, cr, d)| g.crater(x, y, cr, d)).collect();
    let ray_terrain = rays(&g, &uid, -0.22, -0.36, 0.105, 0.76, 12, 0.050)
        + &rays(&g, &uid, 0.06, 0.50, 0.092, 0.82, 14, 0.058);
    let earth_craters = g.crater(-0.22, -0.36, 0.105, 0.46) + &g.crater(0.06, 0.50, 0.092, 0.42)
        + &g.crater(0.44, -0.28, 0.072, 0.36);

    // The sky's star field (`:99-109`).
    let mut stars = String::new();
    let mut seed: i64 = 7;
    for _ in 0..28 {
        let sx = (lcg(&mut seed) % 1000) as f64 / 1000.0 * size as f64;
        let sy = (lcg(&mut seed) % 1000) as f64 / 1000.0 * size as f64;
        if ((sx - cx).powi(2) + (sy - cy).powi(2)).sqrt() > r + 2.0 {
            let s3 = lcg(&mut seed);
            let a = f(0.15 + (s3 % 100) as f64 / 100.0 * 0.55, 2);
            let sr = f(0.12 + (s3 % 10) as f64 / 10.0 * 0.28, 2);
            stars += &format!("<circle cx=\"{}\" cy=\"{}\" r=\"{sr}\" fill=\"white\" fill-opacity=\"{a}\"/>", f(sx, 1), f(sy, 1));
        }
    }

    let defs = format!(
        "<defs>\
<clipPath id=\"disc{uid}\"><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\"/></clipPath>\
<clipPath id=\"lit{uid}\">{lit}</clipPath>\
<mask id=\"night{uid}\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"{size}\" height=\"{size}\"><rect x=\"0\" y=\"0\" width=\"{size}\" height=\"{size}\" fill=\"#000\"/><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"#fff\"/><g fill=\"#000\">{lit}</g></mask>\
<radialGradient id=\"sky{uid}\" cx=\"50%\" cy=\"50%\" r=\"55%\"><stop offset=\"0%\" stop-color=\"#0c1020\"/><stop offset=\"100%\" stop-color=\"#040610\"/></radialGradient>\
<radialGradient id=\"surf{uid}\" cx=\"38%\" cy=\"32%\" r=\"75%\"><stop offset=\"0%\" stop-color=\"#eceade\"/><stop offset=\"30%\" stop-color=\"#d6d4c8\"/><stop offset=\"62%\" stop-color=\"#c0beb2\"/><stop offset=\"82%\" stop-color=\"#aeac9e\"/><stop offset=\"100%\" stop-color=\"#949290\"/></radialGradient>\
<radialGradient id=\"limb{uid}\" cx=\"50%\" cy=\"50%\" r=\"50%\"><stop offset=\"72%\" stop-color=\"#f5f2e8\" stop-opacity=\"0\"/><stop offset=\"90%\" stop-color=\"#f0eedc\" stop-opacity=\"0.16\"/><stop offset=\"100%\" stop-color=\"#e8e6d0\" stop-opacity=\"0.32\"/></radialGradient>\
<radialGradient id=\"earth{uid}\" cx=\"50%\" cy=\"50%\" r=\"55%\"><stop offset=\"0%\" stop-color=\"#31537d\" stop-opacity=\"0.24\"/><stop offset=\"65%\" stop-color=\"#102a51\" stop-opacity=\"0.14\"/><stop offset=\"100%\" stop-color=\"#04080e\" stop-opacity=\"0.03\"/></radialGradient>\
<linearGradient id=\"ray{uid}\" x1=\"0%\" y1=\"0%\" x2=\"100%\" y2=\"0%\"><stop offset=\"0%\" stop-color=\"#dedad0\" stop-opacity=\"1\"/><stop offset=\"100%\" stop-color=\"#dedad0\" stop-opacity=\"0\"/></linearGradient>\
<filter id=\"noise{uid}\" x=\"-5%\" y=\"-5%\" width=\"110%\" height=\"110%\" color-interpolation-filters=\"sRGB\">\
<feTurbulence type=\"fractalNoise\" baseFrequency=\"0.70 0.65\" numOctaves=\"4\" seed=\"8\" result=\"turb\"/>\
<feColorMatrix type=\"saturate\" values=\"0\" in=\"turb\" result=\"grey\"/>\
<feComposite in=\"grey\" in2=\"SourceGraphic\" operator=\"in\" result=\"masked\"/>\
<feBlend in=\"SourceGraphic\" in2=\"masked\" mode=\"multiply\" result=\"textured\"/>\
<feComponentTransfer in=\"textured\"><feFuncR type=\"linear\" slope=\"0.95\" intercept=\"0.03\"/><feFuncG type=\"linear\" slope=\"0.95\" intercept=\"0.03\"/><feFuncB type=\"linear\" slope=\"0.93\" intercept=\"0.02\"/></feComponentTransfer>\
</filter>\
<filter id=\"spec{uid}\" x=\"-10%\" y=\"-10%\" width=\"120%\" height=\"120%\" color-interpolation-filters=\"sRGB\">\
<feTurbulence type=\"fractalNoise\" baseFrequency=\"0.52 0.48\" numOctaves=\"3\" seed=\"12\" result=\"bumpMap\"/>\
<feColorMatrix type=\"matrix\" values=\"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0 0 0 -0.25\" in=\"bumpMap\" result=\"bumpA\"/>\
<feComposite in=\"bumpA\" in2=\"SourceGraphic\" operator=\"in\" result=\"bumpC\"/>\
<feSpecularLighting in=\"bumpC\" surfaceScale=\"4.2\" specularConstant=\"0.85\" specularExponent=\"26\" lighting-color=\"#f0eedc\" result=\"spec\"><fePointLight x=\"{lx}\" y=\"{ly}\" z=\"{lz}\"/></feSpecularLighting>\
<feComposite in=\"spec\" in2=\"SourceGraphic\" operator=\"in\" result=\"specC\"/>\
<feBlend in=\"SourceGraphic\" in2=\"specC\" mode=\"screen\"/>\
</filter>\
<filter id=\"tglow{uid}\"><feGaussianBlur stdDeviation=\"{glow}\"/></filter>\
</defs>",
        lx = f(g.lx, 2), ly = f(g.ly, 2), lz = f(g.lz, 2), glow = f(r * 0.038, 2),
        size = n(size as f64), cx = n(cx), cy = n(cy), r = n(r)
    );

    let mut s = format!(
        "<svg viewBox=\"0 0 32 32\" width=\"{sz}\" height=\"{sz}\" style=\"display:block\" \
         aria-hidden=\"true\" xmlns=\"http://www.w3.org/2000/svg\">{defs}",
        sz = crate::scene_build::icons::num(size)
    );
    // Sky plate + stars (`:138-139`).
    s += &format!("<rect x=\"0\" y=\"0\" width=\"{size}\" height=\"{size}\" rx=\"4\" fill=\"url(#sky{uid})\"/>",
        size = n(32.0));
    s += &stars;
    // The disc (`:140-154`).
    s += &format!("<g clip-path=\"url(#disc{uid})\">");
    s += &format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"#0c0e18\"/>", cx = n(cx), cy = n(cy), r = n(r));
    s += &format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"url(#earth{uid})\"/>", cx = n(cx), cy = n(cy), r = n(r));
    s += &format!(
        "<g mask=\"url(#night{uid})\" opacity=\"{}\"><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"url(#surf{uid})\"/><g opacity=\"{}\">{maria}{earth_craters}</g></g>",
        f(g.earthshine_opacity, 3), f(g.earth_detail_opacity, 3), cx = n(cx), cy = n(cy), r = n(r)
    );
    s += &format!("<g clip-path=\"url(#lit{uid})\">");
    s += &format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"url(#surf{uid})\"/>", cx = n(cx), cy = n(cy), r = n(r));
    s += &format!("<g filter=\"url(#noise{uid})\"><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"url(#surf{uid})\"/></g>", cx = n(cx), cy = n(cy), r = n(r));
    s += &maria;
    s += &crater_terrain;
    s += &ray_terrain;
    s += &format!(
        "<g filter=\"url(#spec{uid})\" opacity=\"{}\"><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"url(#surf{uid})\"/></g>",
        f(0.28 + 0.72 * g.detail_relief, 3), cx = n(cx), cy = n(cy), r = n(r)
    );
    s += &format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"url(#limb{uid})\"/>", cx = n(cx), cy = n(cy), r = n(r));
    s += "</g>";
    if !terminator.is_empty() {
        s += &format!(
            "<g clip-path=\"url(#lit{uid})\"><path d=\"{terminator}\" stroke=\"#c9d7ee\" stroke-opacity=\"{}\" stroke-width=\"{}\" fill=\"none\"/><path d=\"{terminator}\" stroke=\"#9bb9e8\" stroke-opacity=\"{}\" stroke-width=\"{}\" fill=\"none\" filter=\"url(#tglow{uid})\"/></g>",
            f(g.terminator_opacity, 3), f(r * 0.040, 2), f(g.terminator_opacity * 0.72, 3), f(r * 0.070, 2)
        );
    }
    s += "</g>";
    s += &format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"none\" stroke=\"rgba(180,176,158,0.20)\" stroke-width=\"0.6\"/>", cx = n(cx), cy = n(cy), r = n(r));
    s += "</svg>";
    s
}
