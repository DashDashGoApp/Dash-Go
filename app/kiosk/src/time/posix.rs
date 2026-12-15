//! `posix` — the POSIX TZ "tail" string in a TZif v2+ footer (RFC 8536 §3.2 / tzfile(5)),
//! governing civil time past the last explicit transition — exactly what glibc (and therefore
//! the WebKitGTK/V8 the 1.5.26 browser runs on) applies there.
//!
//! Grammar: `std[off][dst[off]],rule,rule` where rule is `Jn` (1–365, Feb 29 uncounted),
//! `n` (0–365, Feb 29 counted), `Mm.w.d` (month 1–12, week 1–5 with 5 = last, day 0=Sun–6),
//! each with optional `/time` (`hh[[:mm[:ss]][.frac]]`, signed, may exceed ±24 h for e.g.
//! Cairo's `M10.5.4/24`). Default time is 02:00:00; the default rule when a DST zone omits
//! rules is the US pattern `M3.2.0,M11.1.0`. Transition `/time` is wall clock in the zone type
//! that is in effect *before* the transition. Offsets are POSIX-style (west positive: `IST-1`
//! ⇒ +1 h east); a DST entry without an offset is std+1 h; negative savings are supported
//! (Europe/Dublin's winter-GMT footer `IST-1GMT0,M10.5.0,M3.5.0/1`).
use super::civil::{days_from_civil, weekday_of_epoch_day};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    J(i64), // 1..=365, leap day not counted
    N(i64), // 0..=365, leap day counted
    M(i64, i64, i64), // month, week (5 = last), weekday (0 = Sunday)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub rule: Rule,
    pub time: i64, // seconds into the local day, may be negative or >= 86_400
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PosixTz {
    pub std_off: i64, // east positive seconds
    pub dst: Option<DstPart>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DstPart {
    pub off: i64,
    pub start: Change,
    pub end: Change,
}

const US_START: Change = Change { rule: Rule::M(3, 2, 0), time: 7200 };
const US_END: Change = Change { rule: Rule::M(11, 1, 0), time: 7200 };

impl PosixTz {
    /// Parses the tail string; `None` on malformed input (caller then keeps the last ttinfo,
    /// matching glibc's fallback). Names are parsed but unused (the port needs no abbreviations).
    pub fn parse(s: &str) -> Option<PosixTz> {
        let b: Vec<char> = s.chars().collect();
        let mut p = 0usize;
        let std_off;
        let mut dst = None;
        {
            let name_len = scan_name(&b, p)?;
            if name_len == 0 {
                return None;
            }
            p += name_len;
            std_off = -scan_offset(&mut p, &b)?; // POSIX west-positive -> east-positive seconds
            let (name_len, off, start, end) = match scan_name(&b, p) {
                Some(0) | None => (0, None, None, None),
                Some(n) => {
                    let mut q = p + n;
                    let o = scan_offset(&mut q, &b);
                    if b.get(q) == Some(&',') {
                        q += 1;
                        let c1 = scan_change(&mut q, &b)?;
                        if b.get(q) != Some(&',') {
                            return None;
                        }
                        q += 1;
                        let c2 = scan_change(&mut q, &b)?;
                        if q != b.len() {
                            return None; // trailing junk is a malformed tail
                        }
                        (n, o, Some(c1), Some(c2))
                    } else {
                        (n, o, None, None) // no rules: US default, unless garbage follows
                    }
                }
            };
            if name_len > 0 {
                let dst_off = off.map(|o| -o).unwrap_or(std_off + 3600); // negate POSIX as-written, default std+1h
                dst = Some(DstPart {
                    off: dst_off,
                    start: start.unwrap_or(US_START),
                    end: end.unwrap_or(US_END),
                });
            }
        }
        if dst.is_some_and(|d| d.off == std_off) {
            dst = None; // "same offset both ways" is equivalent to no DST
        }
        Some(PosixTz { std_off, dst })
    }

    pub const fn std_offset(&self) -> i64 {
        self.std_off
    }

    /// Offset (east-positive seconds) at UTC instant `t`.
    pub fn offset_at(&self, t: i64) -> i64 {
        match self.dst {
            None => self.std_off,
            Some(d) => {
                if self.dst_active(t, &d) { d.off } else { self.std_off }
            }
        }
    }

    /// The DST interval(s) covering `t`: evaluate the rule pair for the local years around `t`
    /// and test membership. Northern rules have start < end within the year; southern rules
    /// (e.g. Sydney `M10.1.0/2,M4.1.0/3`) wrap the new year as [start(Y), end(Y+1)).
    fn dst_active(&self, t: i64, d: &DstPart) -> bool {
        let y0 = super::civil::civil_from_days((t + self.std_off).div_euclid(86_400)).0;
        for y in [y0 - 1, y0, y0 + 1] {
            let jan1 = days_from_civil(y, 1, 1) * 86_400;
            let s_loc = jan1 + self.rule_day(d.start.rule, y) * 86_400 + d.start.time;
            // Wall clock in the before-type -> UTC: subtract that type's offset.
            let su = s_loc - self.std_off;
            if t < su {
                continue;
            }
            let e_loc = jan1 + self.rule_day(d.end.rule, y) * 86_400 + d.end.time;
            if s_loc < e_loc {
                let eu = e_loc - d.off;
                if t < eu {
                    return true;
                }
            } else {
                // Southern wrap: DST runs start(Y) .. end(Y+1).
                let jan1n = days_from_civil(y + 1, 1, 1) * 86_400;
                let eu_next = jan1n + self.rule_day(d.end.rule, y + 1) * 86_400 + d.end.time - d.off;
                if t < eu_next {
                    return true;
                }
            }
        }
        false
    }

    /// Days from Jan 1 of `y` to the day the rule selects (J/n/M forms).
    pub(crate) fn rule_day(&self, r: Rule, y: i64) -> i64 {
        let jan1 = days_from_civil(y, 1, 1);
        match r {
            Rule::J(n) => {
                let n = n.clamp(1, 365);
                // Day n counting Feb 29 as nonexistent: day n of the 365-day non-leap calendar.
                let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
                let (mo, da) = nth_day_no_leap(n);
                let adj = if leap && (mo, da) > (2, 28) { 1 } else { 0 };
                days_from_civil(y, mo, da) - jan1 + adj
            }
            Rule::N(n) => {
                let max = if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 366 } else { 365 };
                let n = n.clamp(0, max - 1);
                days_from_civil(y, 1, 1 + n) - jan1
            }
            Rule::M(mo, w, wd) => {
                let mo = mo.clamp(1, 12);
                let w = w.clamp(1, 5);
                let first = days_from_civil(y, mo, 1);
                let first_wd = weekday_of_epoch_day(first); // 0=Sun
                let dim = super::civil::days_in_month(y, mo as u32);
                let nth = 1 + (7 + wd - first_wd) % 7 + (w - 1) * 7; // day-of-month of week w
                let dom = if nth > dim { nth - 7 } else { nth }; // week 5 = "last", short weeks fold
                first - jan1 + (dom - 1)
            }
        }
    }
}

/// (month, day) of the n-th day (1-based) of a non-leap year.
fn nth_day_no_leap(n: i64) -> (i64, i64) {
    const LEN: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut n = n;
    for (i, &l) in LEN.iter().enumerate() {
        if n <= l {
            return (i as i64 + 1, n);
        }
        n -= l;
    }
    (12, 31)
}

/// Scans a zone name (`<...>` bracketed form or bare token); returns its char length or None
/// if a name cannot even start (e.g. at `,`/EOF). A bare token stops at `,`, `=` and at any
/// `+`/`-`/digit, which can only begin the offset field (POSIX names carry no signs).
fn scan_name(b: &[char], p: usize) -> Option<usize> {
    if b.get(p) == Some(&'<') {
        let close = (p + 1..b.len()).find(|&i| b[i] == '>')?;
        return Some(close + 1 - p);
    }
    let mut q = p;
    while q < b.len() && b[q] != ',' && b[q] != '=' && b[q] != '+' && b[q] != '-' && !b[q].is_ascii_digit() {
        q += 1;
    }
    Some(q - p)
}

/// Scans `[+-]?hh[:mm[:ss]]` (also `hh:mm` / signed) and returns the **POSIX-as-written** value
/// (west-positive, e.g. `IST-1` → −3600); callers negate for east-positive seconds.
/// Returns None when no offset is present (which is legal only for the DST part).
fn scan_offset(p: &mut usize, b: &[char]) -> Option<i64> {
    let start = *p;
    let sign = match b.get(*p) {
        Some('+') => {
            *p += 1;
            1
        }
        Some('-') => {
            *p += 1;
            -1
        }
        Some(c) if c.is_ascii_digit() => 1,
        _ => return None,
    };
    let h = scan_num(p, b)?;
    let m = if b.get(*p) == Some(&':') {
        *p += 1;
        scan_num(p, b)?
    } else {
        0
    };
    let s = if b.get(*p) == Some(&':') {
        *p += 1;
        scan_num(p, b)?
    } else {
        0
    };
    if h > 167 || m > 59 || s > 59 {
        *p = start;
        return None;
    }
    Some(sign * (h * 3600 + m * 60 + s))
}

fn scan_num(p: &mut usize, b: &[char]) -> Option<i64> {
    let start = *p;
    while *p < b.len() && b[*p].is_ascii_digit() {
        *p += 1;
    }
    if *p == start {
        return None;
    }
    b[start..*p].iter().collect::<String>().parse().ok()
}

/// Scans `rule[/time]`.
fn scan_change(p: &mut usize, b: &[char]) -> Option<Change> {
    let rule = match b.get(*p) {
        Some('J') => {
            *p += 1;
            Rule::J(scan_num(p, b)?)
        }
        Some('M') => {
            *p += 1;
            let mo = scan_num(p, b)?;
            if b.get(*p) != Some(&'.') {
                return None;
            }
            *p += 1;
            let w = scan_num(p, b)?;
            if b.get(*p) != Some(&'.') {
                return None;
            }
            *p += 1;
            let wd = scan_num(p, b)?;
            Rule::M(mo, w, wd)
        }
        Some(c) if c.is_ascii_digit() => Rule::N(scan_num(p, b)?),
        _ => return None,
    };
    let mut time = 7200; // 02:00:00 default
    if b.get(*p) == Some(&'/') {
        *p += 1;
        let sign = match b.get(*p) {
            Some('+') => {
                *p += 1;
                1
            }
            Some('-') => {
                *p += 1;
                -1
            }
            _ => 1,
        };
        let h = scan_num(p, b)?;
        let m = if b.get(*p) == Some(&':') {
            *p += 1;
            scan_num(p, b)?
        } else {
            0
        };
        let s = if b.get(*p) == Some(&':') {
            *p += 1;
            scan_num(p, b)?
        } else {
            0
        };
        if h > 167 || m > 59 || s > 59 {
            return None;
        }
        time = sign * (h * 3600 + m * 60 + s);
        if b.get(*p) == Some(&'.') {
            *p += 1; // fractional seconds: tzdata never emits one; accepted and ignored
            scan_num(p, b)?;
        }
    }
    Some(Change { rule, time })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_real_tails() {
        assert_eq!(PosixTz::parse("UTC0").unwrap(), PosixTz { std_off: 0, dst: None });
        assert_eq!(PosixTz::parse("<+0545>-5:45").unwrap().std_off, 5 * 3600 + 45 * 60);
        assert_eq!(PosixTz::parse("<-03>3").unwrap().std_off, -3 * 3600);
        let d = PosixTz::parse("CST6CDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!((d.std_off, d.dst.unwrap().off), (-6 * 3600, -5 * 3600));
        let dub = PosixTz::parse("IST-1GMT0,M10.5.0,M3.5.0/1").unwrap();
        assert_eq!((dub.std_off, dub.dst.unwrap().off), (3600, 0)); // negative savings
        let lh = PosixTz::parse("<+1030>-10:30<+11>-11,M10.1.0,M4.1.0").unwrap();
        assert_eq!((lh.std_off, lh.dst.unwrap().off), (10 * 3600 + 30 * 60, 11 * 3600));
        let cai = PosixTz::parse("EET-2EEST,M4.5.5/0,M10.5.4/24").unwrap();
        assert_eq!((cai.dst.unwrap().start.time, cai.dst.unwrap().end.time), (0, 24 * 3600));
        let ch = PosixTz::parse("<+1245>-12:45<+1345>,M9.5.0/2:45,M4.1.0/3:45").unwrap();
        assert_eq!((ch.std_off, ch.dst.unwrap().start.time), (12 * 3600 + 45 * 60, 2 * 3600 + 45 * 60));
        assert!(PosixTz::parse("CST6CDT,M3.2.0").is_none()); // trailing junk / missing rule
    }
    #[test]
    fn offsets_on_footer_days() {
        use super::super::civil::days_from_civil;
        let cst = PosixTz::parse("CST6CDT,M3.2.0,M11.1.0").unwrap();
        let d = |y, m, dd, secs| days_from_civil(y, m, dd) * 86_400 + secs;
        assert_eq!(cst.offset_at(d(2038, 1, 15, 0)), -6 * 3600);
        assert_eq!(cst.offset_at(d(2038, 7, 1, 0)), -5 * 3600);
        // Chicago 2038: DST starts Mar 14 02:00 CST = 08:00Z; ends Nov 7 02:00 CDT = 07:00Z.
        assert_eq!(cst.offset_at(d(2038, 3, 14, 8 * 3600) - 1), -6 * 3600);
        assert_eq!(cst.offset_at(d(2038, 3, 14, 8 * 3600)), -5 * 3600);
        let sy = PosixTz::parse("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        // Sydney wraps the new year: DST active Jan 2038, off Jul 2038 (southern hemisphere).
        assert_eq!(sy.offset_at(d(2038, 1, 20, 0)), 11 * 3600);
        assert_eq!(sy.offset_at(d(2038, 7, 20, 0)), 10 * 3600);
        // ends Apr 4 2038 03:00 local AEDT = Apr 3 16:00Z
        assert_eq!(sy.offset_at(d(2038, 4, 3, 16 * 3600) - 1), 11 * 3600);
        assert_eq!(sy.offset_at(d(2038, 4, 3, 16 * 3600)), 10 * 3600);
        // Cairo /24 end: M10.5.4/24 (last Thu Oct) at 24:00 local EEST => 00:00 local the next day.
        let cai = PosixTz::parse("EET-2EEST,M4.5.5/0,M10.5.4/24").unwrap();
        assert_eq!(cai.offset_at(d(2038, 10, 28, 0)), 3 * 3600); // Thu Oct 28 local: still EEST
        assert_eq!(cai.offset_at(d(2038, 10, 29, 0)), 2 * 3600); // local 00:00 Fri Oct 29: EET again
    }
}
