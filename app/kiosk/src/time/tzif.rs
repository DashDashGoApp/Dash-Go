//! `tzif` — minimal RFC 8536 TZif v1/v2/v3 reader (TZ-3b / V9 format used by /etc/localtime
//! and /usr/share/zoneinfo on the target Debian hosts). No leap seconds (JS Date ignores them),
//! no abbreviation strings (wall-clock fields + offset are all the timeline port needs).
//! Prefers the v2/v3 block (64-bit transition times); falls back to v1 when the file has none.
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TtInfo {
    /// Offset from UTC in seconds, positive east (TZif `gmtoff`).
    pub gmtoff: i32,
    pub isdst: bool,
}

#[derive(Debug, Clone)]
pub struct Tzif {
    /// Sorted (non-decreasing) transition times, epoch seconds.
    pub trans: Vec<i64>,
    /// Per-transition index into `tt`.
    pub ttidx: Vec<u8>,
    pub tt: Vec<TtInfo>,
    /// POSIX TZ string from the v2+ footer (`\nTZ\n`), when present and non-empty.
    pub tail: Option<String>,
}

#[derive(Debug)]
pub enum TzifError {
    TooShort,
    BadMagic,
    BadBlock,
}
impl fmt::Display for TzifError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TzifError::TooShort => write!(f, "file shorter than a TZif header"),
            TzifError::BadMagic => write!(f, "missing TZif magic"),
            TzifError::BadBlock => write!(f, "truncated or malformed TZif block"),
        }
    }
}

fn be_i32(b: &[u8], at: usize) -> i32 {
    i32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn be_u32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

struct Header {
    isut: u32,
    isstd: u32,
    leap: u32,
    ttcnt: u32,
    typecnt: u32,
    charcnt: u32,
}

/// Reads one header (24B after the 20B file header is 6×u32 counts).
fn header(b: &[u8], at: usize) -> Result<Header, TzifError> {
    if at + 24 > b.len() {
        return Err(TzifError::TooShort);
    }
    Ok(Header {
        isut: be_u32(b, at),
        isstd: be_u32(b, at + 4),
        leap: be_u32(b, at + 8),
        ttcnt: be_u32(b, at + 12),
        typecnt: be_u32(b, at + 16),
        charcnt: be_u32(b, at + 20),
    })
}

/// Parses the data block following a header at `at` (24 bytes of counts); returns the block and
/// the byte offset just past it (`time_size`: 4 for v1, 8 for v2+).
fn block(b: &[u8], at: usize, h: &Header, time_size: usize) -> Result<(Tzif, usize), TzifError> {
    let n = h.ttcnt as usize;
    let tc = h.typecnt as usize;
    let body = at + 24;
    let t_end = body.checked_add(n * time_size).ok_or(TzifError::BadBlock)?;
    let i_end = t_end.checked_add(n).ok_or(TzifError::BadBlock)?;
    let tt_end = i_end.checked_add(tc * 6).ok_or(TzifError::BadBlock)?;
    let c_end = tt_end.checked_add(h.charcnt as usize).ok_or(TzifError::BadBlock)?;
    let l_end = c_end.checked_add(h.leap as usize * (4 + time_size)).ok_or(TzifError::BadBlock)?;
    let s_end = l_end.checked_add(h.isstd as usize + h.isut as usize).ok_or(TzifError::BadBlock)?;
    if s_end > b.len() || tc == 0 {
        return Err(TzifError::BadBlock);
    }
    let mut tz = Tzif { trans: Vec::with_capacity(n), ttidx: Vec::with_capacity(n), tt: Vec::with_capacity(tc), tail: None };
    for k in 0..n {
        let t = if time_size == 4 { be_i32(b, body + 4 * k) as i64 } else {
            let p = body + 8 * k;
            i64::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3], b[p + 4], b[p + 5], b[p + 6], b[p + 7]])
        };
        tz.trans.push(t);
        let idx = b[t_end + k];
        // FX39: RFC 8536 — the transition-type index names a local time TYPE. An index past
        // `typecnt` used to survive parsing and then panic EVERY consumer that looks it up
        // (`tz.tt[ttidx[i] as usize]`, the offset for a wall-clock instant), so it is a bad block.
        if idx as usize >= tc {
            return Err(TzifError::BadBlock);
        }
        tz.ttidx.push(idx);
    }
    for k in 0..tc {
        let p = i_end + 6 * k;
        tz.tt.push(TtInfo { gmtoff: be_i32(b, p), isdst: b[p + 4] != 0 });
    }
    Ok((tz, s_end))
}

impl Tzif {
    pub fn parse(b: &[u8]) -> Result<Tzif, TzifError> {
        if b.len() < 44 || &b[0..4] != b"TZif" {
            return if b.len() < 4 { Err(TzifError::TooShort) } else { Err(TzifError::BadMagic) };
        }
        let version = b[4];
        let (mut tz, mut off) = {
            let h = header(b, 20)?;
            block(b, 20, &h, 4)?
        };
        if version >= b'2' && off + 44 <= b.len() && &b[off..off + 4] == b"TZif" {
            let h = header(b, off + 20)?;
            let (tz2, after) = block(b, off + 20, &h, 8)?;
            tz = tz2;
            off = after;
            // POSIX TZ string between the two bare newlines that bracket the footer.
            if off < b.len() && b[off] == b'\n'
                && let Some(end) = b[off + 1..].iter().position(|&c| c == b'\n') {
                    let s = std::str::from_utf8(&b[off + 1..off + 1 + end]).unwrap_or("");
                    if !s.is_empty() {
                        tz.tail = Some(s.to_string());
                    }
                }
        }
        if tz.trans.len() >= 2 && tz.trans.windows(2).any(|w| w[0] > w[1]) {
            return Err(TzifError::BadBlock); // RFC 8536 requires non-decreasing transition times
        }
        Ok(tz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(name: &str) -> Vec<u8> {
        std::fs::read(format!("/usr/share/zoneinfo/{name}")).expect("system tzdata")
    }
    #[test]
    fn parses_system_zones() {
        let t = Tzif::parse(&sample("America/Chicago")).unwrap();
        assert!(t.trans.len() > 100 && t.tt.len() >= 2);
        assert_eq!(t.tail.as_deref(), Some("CST6CDT,M3.2.0,M11.1.0"));
        // v2 block in use: a pre-1900 transition exists (v1 32-bit would hold it too, but the
        // tail string only exists in v2+).
        assert!(t.trans[0] < -2_000_000_000);
        assert_eq!(Tzif::parse(&sample("UTC")).unwrap().tail.as_deref(), Some("UTC0"));
    }
    /// A minimal v1 TZif built here (no system tzdata): magic + reserved + 6 counts, `n`
    /// 4-byte transitions an hour apart, `n` type indices, two local time types, 8 abbr bytes.
    fn tzif_v1(ttidx: &[u8]) -> Vec<u8> {
        let (n, tc, cc) = (ttidx.len(), 2u32, 8u32);
        let mut b = Vec::new();
        b.extend_from_slice(b"TZif1"); // magic + version '1' (v1 only: no 64-bit block, no footer)
        b.extend_from_slice(&[0u8; 15]); // reserved
        for v in [0u32, 0, 0, n as u32, tc, cc] { b.extend_from_slice(&v.to_be_bytes()); }
        for t in 0..n { b.extend_from_slice(&((t as i32) * 3600).to_be_bytes()); }
        b.extend_from_slice(ttidx);
        b.extend_from_slice(&(-21600i32).to_be_bytes()); b.push(0); b.push(0); // LMT  -6h, abbr 0
        b.extend_from_slice(&(-18000i32).to_be_bytes()); b.push(0); b.push(4); // CST  -5h, abbr 4
        b.extend_from_slice(b"LMT\0CST\0");
        b
    }

    /// FX39: a transition-type index past `typecnt` is a malformed block, not a time zone. Before
    /// the check `parse` returned Ok and the first `tt[ttidx[i]]` lookup panicked the frame.
    #[test]
    fn a_transition_type_index_past_typecnt_is_rejected() {
        let ok = Tzif::parse(&tzif_v1(&[0, 1])).expect("a well-formed v1 block still parses");
        assert_eq!((ok.ttidx.clone(), ok.tt.len(), ok.trans.len()), (vec![0u8, 1], 2, 2));
        assert_eq!(ok.tt[ok.ttidx[1] as usize].gmtoff, -18000);
        for bad in [[0u8, 2], [9, 0], [0, 255]] {
            assert!(matches!(Tzif::parse(&tzif_v1(&bad)), Err(TzifError::BadBlock)),
                "ttidx {bad:?} with typecnt 2 must be a BadBlock, got {:?}", Tzif::parse(&tzif_v1(&bad)).map(|t| t.ttidx));
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(Tzif::parse(b"not a tz file at all, really not").is_err());
        assert!(Tzif::parse(&[]).is_err());
        let mut t = sample("UTC");
        t[0] = b'X';
        assert!(Tzif::parse(&t).is_err());
    }
}
