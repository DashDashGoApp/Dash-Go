//! Widths and the greedy line walk: `complimentLiteWidth/TokenChunks/LineCount`
//! (messages-lite-fit.js:117-158) over T2 `Replay::measure` widths.

use crate::render::Replay;

use super::metrics::*;


/// Widths the fit algorithm asks the engine for, counted for reporting only.
///
/// FX42: `width` goes through `Replay::measure_cached` — the fit search probes the same strings
/// hundreds of times per message (each greedy-wrap candidate, then its bare word, then every
/// chunk prefix of an over-long token, at every size the binary search tries), and shaping each
/// probe from scratch was the whole cost of the lane's per-rotation refit. The memo is keyed on
/// exactly the axes measured (`(text, stack, weight, px, ls)`), so a hit returns the same
/// `TextMetrics` bits `measure` would rebuild (`render/measure.rs` documents it as a
/// deterministic memo; eviction is only a cost). [`MeasureCtx::reference`] is the pre-FX42
/// uncached seam, kept for the equivalence test.
pub struct MeasureCtx<'a> {
    rp: &'a mut Replay,
    pub queries: u64,
    cached: bool,
}

impl MeasureCtx<'_> {
    pub fn new(rp: &'_ mut Replay) -> MeasureCtx<'_> {
        MeasureCtx { rp, queries: 0, cached: true }
    }
    /// The uncached seam (the pre-FX42 `rp.measure` call): the reference side of the
    /// `lane_plan` == `lane_plan_reference` equivalence test.
    pub fn reference(rp: &'_ mut Replay) -> MeasureCtx<'_> {
        MeasureCtx { rp, queries: 0, cached: false }
    }
    /// `TextMetrics::width` for (text, stack, px) — the seam that replaces `ctx.measureText`.
    pub(crate) fn width(&mut self, text: &str, stack: &str, px: f64) -> f32 {
        self.queries += 1;
        if self.cached {
            self.rp.measure_cached(text, stack, 800, px as f32, 0.0).width
        } else {
            self.rp.measure(text, stack, 800, px as f32, 0.0).width
        }
    }
}

/// `complimentLiteWidth` (messages-lite-fit.js:118-127): measured advance sum + letterSpacing per
/// inter-character gap (the oracle measures with ls=0, matching), biased +3% (fonts ready) or
/// +4.5% (pre-font fallback) because canvas is a wrapping predictor, not WebKit.
pub fn lite_width(ctx: &mut MeasureCtx, text: &str, size: f64, m: &LiteMetrics) -> f64 {
    let chars = text.chars().count() as f64;
    let measured = if size.is_nan() {
        chars * f64::NAN
    } else {
        f64::from(ctx.width(text, &m.family, size))
    };
    let raw = measured + js_max(0.0, chars - 1.0) * m.letter_spacing;
    raw * (if m.fonts_ready { 1.03 } else { 1.045 })
}

/// `complimentLiteTokenChunks` (messages-lite-fit.js:128-137): greedy per-character split of an
/// over-long token (CSS `overflow-wrap:anywhere` model), with the JS always-push-last-chunk quirk.
pub fn token_chunks(
    ctx: &mut MeasureCtx,
    token: &str,
    size: f64,
    m: &LiteMetrics,
    max_width: f64,
) -> Vec<String> {
    if lite_width(ctx, token, size, m) <= max_width {
        return vec![token.to_string()];
    }
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for glyph in token.chars() {
        let next = format!("{current}{glyph}");
        if !current.is_empty() && lite_width(ctx, &next, size, m) > max_width {
            out.push(std::mem::take(&mut current));
            current.push(glyph);
        } else {
            current = next;
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    if out.is_empty() {
        out.push(token.to_string());
    }
    out
}

/// `complimentLiteLineCount` (messages-lite-fit.js:138-158): greedy word wrap over the display
/// text, per-glyph chunking of over-long words, counting up to `limit` (early-exit like the JS
/// `add/addSourceLine` guards; the returned count is what the JS returns, no clamping).
pub fn line_count(ctx: &mut MeasureCtx, text: &str, size: f64, m: &LiteMetrics, limit: i64) -> i64 {
    let display = display_text(text);
    if display.is_empty() {
        return 1;
    }
    let max_width = js_max(1.0, m.content_width);
    let mut lines: i64 = 0;
    'source: for source in display.split('\n') {
        lines += 1;
        if lines > limit {
            break 'source;
        }
        let mut current = String::new();
        for word in clean_text(source).split(' ') {
            if word.is_empty() {
                continue;
            }
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if lite_width(ctx, &candidate, size, m) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines += 1;
                current = String::new();
                if lines > limit {
                    break 'source;
                }
            }
            if lite_width(ctx, word, size, m) <= max_width {
                current = word.to_string();
                continue;
            }
            let chunks = token_chunks(ctx, word, size, m, max_width);
            for (i, chunk) in chunks.into_iter().enumerate() {
                if i > 0 {
                    lines += 1;
                    if lines > limit {
                        break 'source;
                    }
                }
                current = chunk;
            }
        }
    }
    js_max(1.0, lines as f64) as i64
}

/// Same greedy walk as `line_count`, keeping the line pieces (the boundary diagnostics lane: the
/// gate compares these against the WebKit harness's recorded pieces at the deciding sizes). The
/// piece count always equals `line_count(text, size, m, target)` for the sizes the fit search
/// probes (the JS walk never early-exits without having pushed every consumed piece).
pub fn line_pieces(
    ctx: &mut MeasureCtx,
    text: &str,
    size: f64,
    m: &LiteMetrics,
    target: i64,
) -> Vec<String> {
    let display = display_text(text);
    if display.is_empty() {
        return vec![String::new()];
    }
    let max_width = js_max(1.0, m.content_width);
    let mut out: Vec<String> = Vec::new();
    'source: for source in display.split('\n') {
        if (out.len() as i64) > target {
            break 'source;
        }
        let mut current = String::new();
        let flush = |out: &mut Vec<String>, current: &mut String| {
            if !current.is_empty() {
                out.push(std::mem::take(current));
            }
        };
        for word in clean_text(source).split(' ') {
            if word.is_empty() {
                continue;
            }
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if lite_width(ctx, &candidate, size, m) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                flush(&mut out, &mut current);
                if (out.len() as i64) > target {
                    break 'source;
                }
            }
            if lite_width(ctx, word, size, m) <= max_width {
                current = word.to_string();
                continue;
            }
            let mut chunks = token_chunks(ctx, word, size, m, max_width).into_iter();
            if let Some(first) = chunks.next() {
                current = first;
            }
            for chunk in chunks {
                flush(&mut out, &mut current);
                if (out.len() as i64) > target {
                    break 'source;
                }
                current = chunk;
            }
        }
        flush(&mut out, &mut current);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Every string the `line_count` walk asks the width engine about at `size`, in walk order
/// (candidate joins, bare words, over-long-token chunk prefixes; repeats included, one entry
/// per `complimentLiteWidth` call) — the comparison lane the C4b capture uses so both engines
/// answer the identical positional query sequence at a disagreement's boundary sizes.
pub fn walk_candidates(ctx: &mut MeasureCtx, text: &str, size: f64, m: &LiteMetrics) -> Vec<String> {
    let mut q: Vec<String> = Vec::new();
    let display = display_text(text);
    if display.is_empty() {
        q.push(String::new());
        return q;
    }
    let max_width = js_max(1.0, m.content_width);
    for source in display.split('\n') {
        let mut current = String::new();
        for word in clean_text(source).split(' ') {
            if word.is_empty() {
                continue;
            }
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            q.push(candidate.clone());
            if lite_width(ctx, &candidate, size, m) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                current = String::new();
            }
            q.push(word.to_string());
            if lite_width(ctx, word, size, m) <= max_width {
                current = word.to_string();
                continue;
            }
            // token_chunks: whole-word query (again, like the JS), then every growing prefix.
            q.push(word.to_string());
            let mut chunk = String::new();
            for glyph in word.chars() {
                let next = format!("{chunk}{glyph}");
                q.push(next.clone());
                if !chunk.is_empty() && lite_width(ctx, &next, size, m) > max_width {
                    out_chunk_reset(&mut chunk, glyph, &mut q);
                } else {
                    chunk = next;
                }
            }
            if !chunk.is_empty() {
                q.push(chunk.clone()); // the JS current-width re-query of the last chunk
                current = chunk;
            }
        }
    }
    q
}

fn out_chunk_reset(chunk: &mut String, glyph: char, q: &mut Vec<String>) {
    *chunk = glyph.to_string();
    q.push(chunk.clone());
}
