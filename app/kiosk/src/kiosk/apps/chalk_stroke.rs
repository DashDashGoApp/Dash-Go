//! The chalkboard STROKE model (`normalizeStroke`/`cloneStroke`/`boundsOf`, `chalkboard.js`), split
//! out of `apps/chalk.rs` for the 400-line guard.
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub id: u64,
    pub tool: String,
    pub color: String,
    pub w: f64,
    pub pts: Vec<[f64; 2]>,
    pub persistent: bool,
    pub created_at: i64,
    pub expires_at: i64,
    /// FX38c: a FILL's spans `[y, x1, x2, h]` in board px (`floodFillSpans`, `chalkboard.js:105-106`).
    pub spans: Vec<[f64; 4]>,
    /// FX38c: a fill's own `opacity` (`fillAt`, `:107`; `fillOpacity`, `:102`).
    pub opacity: Option<f64>,
}

impl Stroke {
    /// `strokeWidth(st)`.
    pub fn width(&self) -> f64 {
        match self.tool.as_str() {
            "highlighter" => self.w * 7.0,
            "marker" => self.w * 4.0,
            _ => self.w,
        }
    }

    /// `boundsOf(st)` (`:75`): a fill is its spans' box; a line the points' box padded by
    /// `max(8, width*0.7)`.
    pub fn bounds(&self) -> [f64; 4] {
        if self.tool == "fill" {
            let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            for sp in &self.spans {
                let h = sp[3].max(0.5);
                b = [b[0].min(sp[1]), b[1].min(sp[0]), b[2].max(sp[2]), b[3].max(sp[0] + h)];
            }
            return if b[0].is_finite() { b } else { [0.0; 4] };
        }
        let mut minx = f64::INFINITY;
        let mut miny = f64::INFINITY;
        let mut maxx = f64::NEG_INFINITY;
        let mut maxy = f64::NEG_INFINITY;
        for p in &self.pts {
            minx = minx.min(p[0]);
            maxx = maxx.max(p[0]);
            miny = miny.min(p[1]);
            maxy = maxy.max(p[1]);
        }
        if !minx.is_finite() { return [0.0; 4] }
        let pad = 8.0f64.max(self.width() * 0.7);
        [minx - pad, miny - pad, maxx + pad, maxy + pad]
    }

    /// The 1.5.26 JSON shape (`cloneStroke` drops `bb` and keeps these keys).
    pub fn to_json(&self) -> Value {
        // A pinned stroke carries `expiresAt: null` (`mutateSelected(...expiresAt=null)`, `:157`).
        let exp = if self.persistent && self.expires_at <= 0 { Value::Null } else { json!(self.expires_at) };
        let mut v = json!({
            "id": self.id, "tool": self.tool, "color": self.color, "w": self.w,
            "pts": self.pts.iter().map(|p| json!([p[0], p[1]])).collect::<Vec<_>>(),
            "persistent": self.persistent,
            "createdAt": self.created_at, "expiresAt": exp,
        });
        if !self.spans.is_empty() {
            v["spans"] = json!(self.spans.iter().map(|s| json!([s[0], s[1], s[2], s[3]])).collect::<Vec<_>>());
        }
        if let Some(o) = self.opacity { v["opacity"] = json!(o) }
        v
    }

    /// `fillOpacity(st)` (`:102`).
    pub fn fill_opacity(&self) -> f64 {
        match self.opacity { Some(o) => o.clamp(0.12, 0.72), None => if self.color == "auto" { 0.24 } else { 0.42 } }
    }

    pub fn from_json(v: &Value) -> Option<Stroke> {
        let pts = v.get("pts")?.as_array()?.iter().filter_map(|p| {
            let a = p.as_array()?;
            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
        }).collect::<Vec<_>>();
        let color = v.get("color").and_then(Value::as_str).unwrap_or("auto").to_string();
        Some(Stroke {
            id: v.get("id").and_then(Value::as_u64).unwrap_or(1),
            tool: v.get("tool").and_then(Value::as_str).unwrap_or("pen").into(),
            color: normalize_color(&color),
            w: v.get("w").and_then(Value::as_f64).unwrap_or(3.0),
            pts,
            persistent: v.get("persistent").and_then(Value::as_bool).unwrap_or(false),
            created_at: v.get("createdAt").and_then(Value::as_i64).unwrap_or(0),
            expires_at: v.get("expiresAt").and_then(Value::as_i64).unwrap_or(0),
            spans: v.get("spans").and_then(Value::as_array).map(|a| a.iter().filter_map(|s| {
                let s = s.as_array()?;
                let f = |i: usize| s.get(i).and_then(Value::as_f64).unwrap_or(0.0);
                Some([f(0), f(1), f(2), f(3)])
            }).collect()).unwrap_or_default(),
            opacity: v.get("opacity").and_then(Value::as_f64),
        })
    }
}

/// `isNeutral` + `normalizeStroke` (`:15-16`): a neutral colour is stored as `auto`.
pub fn normalize_color(c: &str) -> String {
    let l = c.to_ascii_lowercase();
    const NEUTRAL: [&str; 14] = ["auto", "#fff", "#ffffff", "#f5f5f5", "#f4f4f0", "#f3f1ea", "#e8e8e8", "#eee9dd", "#eeeae0", "#1a1a1a", "#111111", "#000000", "#202326", "#24282d"];
    if NEUTRAL.contains(&l.as_str()) { "auto".into() } else { c.to_string() }
}
