//! `tz` — the device-local zone: TZif table + POSIX tail, with JS `Date` local-time semantics.
//!
//! Load order mirrors glibc/V8 (which is what the 1.5.26 browser follows on the device):
//! `$TZ` (a leading `:` stripped; absolute path, else a name under /usr/share/zoneinfo),
//! else `/etc/localtime`, else a fixed-UTC fallback.
//!
//! UTC→local is a table lookup (POSIX tail past the last transition; before the first
//! transition, the first standard-time ttinfo, like glibc). Local→UTC reproduces the two V8
//! corner rules, both verified empirically against Node 26 in this repo's probes (2026-11):
//!   * spring-forward gap:   the wall time is moved forward by the gap (= pre-transition offset),
//!   * fall-back overlap:    the EARLIER of the two instants is used (= pre-transition offset).
//! An unambiguous wall time resolves to its unique instant. These match `new Date(y,m,d,h,mi)`
//! for every probe zone (Chicago, London, Dublin, Sydney, Lord_Howe 30-min, Chatham :45:45,
//! St_Johns, the Apia 2011 24-h dateline gap, Sao_Paulo midnight, Cairo midnight).
use super::civil::{civil_from_days, days_from_civil};
use super::posix::PosixTz;
use super::tzif::{TtInfo, Tzif};

const DAY_MS: i64 = 86_400_000;

/// Local civil fields of one instant (JS `Date` getters' view of the same wall clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i64,
    pub month: u32, // 1..=12
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
    pub offset: i64, // east-positive seconds added to UTC
    pub isdst: bool,
}

#[derive(Clone)]
pub struct Zone {
    name: String,
    trans: Vec<i64>, // epoch seconds, non-decreasing
    tt: Vec<TtInfo>,
    ttidx: Vec<u8>,
    posix: Option<PosixTz>,
}

/// FX39: ONE parsed device zone, keyed by the SPEC it came from (`$TZ`'s value or
/// `/etc/localtime`). `load_default` is on the frame path (scene builds, clock text, control
/// pages, the rotator) and every call re-read the TZif file and re-parsed its transitions; the
/// memo makes it a clone. The spec is part of the key, so a `TZ` change still re-parses, and a
/// failed load is cached under its own spec (the fallback is a function of the same inputs).
static DEFAULT_ZONE: std::sync::OnceLock<std::sync::Mutex<Option<(String, Zone)>>> = std::sync::OnceLock::new();

impl Zone {
    /// The kiosk's device zone: `$TZ` then `/etc/localtime` then UTC (see module docs), memoised.
    pub fn load_default() -> Zone {
        Self::zone_for(&Self::default_spec())
    }

    /// The SPEC `load_default` resolves: `$TZ` (a leading `:` stripped) else `/etc/localtime`.
    fn default_spec() -> String {
        match std::env::var("TZ").ok().filter(|s| !s.is_empty()) {
            Some(tz) => tz.strip_prefix(':').unwrap_or(&tz).to_string(),
            None => "/etc/localtime".to_string(),
        }
    }

    /// The zone for `spec`, from the memo when the spec matches, else loaded and remembered.
    fn zone_for(spec: &str) -> Zone {
        let cell = DEFAULT_ZONE.get_or_init(|| std::sync::Mutex::new(None));
        if let Some((s, z)) = cell.lock().ok().and_then(|g| g.as_ref().map(|(s, z)| (s.clone(), z.clone())))
            && s == spec {
                return z;
            }
        let z = Self::load_spec_or_local(spec);
        if let Ok(mut g) = cell.lock() {
            *g = Some((spec.to_string(), z.clone()));
        }
        z
    }

    /// Load `spec`; an unreadable `$TZ` still falls through to `/etc/localtime` (glibc's rule),
    /// and only then to the fixed UTC zone.
    fn load_spec_or_local(spec: &str) -> Zone {
        if spec != "/etc/localtime" {
            let z = Self::load_spec(spec);
            if z.name != "UTC-fallback" {
                return z;
            }
        }
        if let Ok(b) = std::fs::read("/etc/localtime")
            && let Some(z) = Self::from_bytes("/etc/localtime", &b) {
                return z;
            }
        Zone::utc()
    }

    /// Like [`Zone::load_named`] but `None` instead of a panic when the name does not load
    /// (a config file's `timezone` must never take the kiosk down).
    pub fn try_load_named(name: &str) -> Option<Zone> {
        let z = Self::load_spec(name);
        (z.name != "UTC-fallback").then_some(z)
    }

    /// Load by IANA zone name from the system zoneinfo (what the replay gates use).
    pub fn load_named(name: &str) -> Zone {
        let z = Self::load_spec(name);
        assert!(z.name != "UTC-fallback", "zone {name} not loadable");
        z
    }

    fn load_spec(spec: &str) -> Zone {
        let path = if spec.starts_with('/') { spec.to_string() } else { format!("/usr/share/zoneinfo/{spec}") };
        match std::fs::read(&path) {
            Ok(b) => Self::from_bytes(spec, &b).unwrap_or_else(|| Zone::utc_named("UTC-fallback")),
            Err(_) => Zone::utc_named("UTC-fallback"),
        }
    }

    pub fn utc() -> Zone {
        Zone::utc_named("UTC")
    }
    fn utc_named(n: &str) -> Zone {
        Zone { name: n.to_string(), trans: vec![], tt: vec![TtInfo { gmtoff: 0, isdst: false }], ttidx: vec![], posix: None }
    }

    fn from_bytes(name: &str, b: &[u8]) -> Option<Zone> {
        let t = Tzif::parse(b).ok()?;
        let posix = t.tail.as_deref().and_then(PosixTz::parse);
        Some(Zone { name: name.to_string(), trans: t.trans, tt: t.tt, ttidx: t.ttidx, posix })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Index of the last transition at or before `t_sec` (`None` = before the first).
    fn trans_before(&self, t_sec: i64) -> Option<usize> {
        match self.trans.binary_search(&t_sec) {
            Ok(i) => {
                // duplicates: take the last one
                let mut i = i;
                while i + 1 < self.trans.len() && self.trans[i + 1] == t_sec {
                    i += 1;
                }
                Some(i)
            }
            Err(0) => None,
            Err(k) => Some(k - 1),
        }
    }

    fn tt_at_idx(&self, i: usize) -> TtInfo {
        self.tt[self.ttidx[i] as usize]
    }

    /// ttinfo in effect *before* transition `i` (i.e. at the instant just before it).
    fn tt_before(&self, i: usize) -> TtInfo {
        match self.trans_before(self.trans[i] - 1) {
            Some(j) => self.tt_at_idx(j),
            None => self.first_std_tt(),
        }
    }

    /// glibc: before the first transition use the first non-DST ttinfo, else the first.
    fn first_std_tt(&self) -> TtInfo {
        *self.tt.iter().find(|t| !t.isdst).unwrap_or(&self.tt[0])
    }

    /// Offset (east-positive seconds) at an epoch-ms instant: UTC→local half of the port.
    pub fn offset_sec_at_ms(&self, epoch_ms: i64) -> i64 {
        if self.trans.is_empty() {
            return if let Some(p) = &self.posix { p.offset_at(epoch_ms.div_euclid(1000)) } else { self.tt[0].gmtoff as i64 };
        }
        let t = epoch_ms.div_euclid(1000); // floor: correct for negative epoch too
        match self.trans_before(t) {
            None => self.first_std_tt().gmtoff as i64,
            Some(i) => {
                // Past the last explicit transition the POSIX tail rules (glibc/V8).
                if i + 1 == self.trans.len()
                    && let Some(p) = &self.posix {
                        return p.offset_at(t);
                    }
                self.tt_at_idx(i).gmtoff as i64
            }
        }
    }

    pub fn local(&self, epoch_ms: i64) -> LocalTime {
        let off = self.offset_sec_at_ms(epoch_ms);
        let local = epoch_ms + off * 1000;
        let z = local.div_euclid(DAY_MS);
        let tod = local.rem_euclid(DAY_MS);
        let (year, month, day) = civil_from_days(z);
        let isdst = match self.trans_before(epoch_ms.div_euclid(1000)) {
            Some(i) if !self.trans.is_empty() => self.tt_at_idx(i).isdst,
            _ => self.first_std_tt().isdst,
        };
        LocalTime {
            year,
            month,
            day,
            hour: (tod / 3_600_000) as u32,
            min: (tod / 60_000 % 60) as u32,
            sec: (tod / 1000 % 60) as u32,
            offset: off,
            isdst,
        }
    }

    /// Local wall clock -> epoch ms with JS `new Date(y, mo-1, d, h, mi, s)` semantics
    /// (module docs): unique instant, else overlap → earlier instant, else gap → shifted forward.
    pub fn utc_from_local(&self, year: i64, month: i64, day: i64, hh: i64, mi: i64, ss: i64) -> i64 {
        self.utc_from_local_pick(year, month, day, hh, mi, ss, false)
    }

    /// Fixture-token variant: `second = true` selects the LATER instant of a fall-back overlap
    /// (the recorder's `dup` convention — token suffix `-x`; the recorder resolves the same token
    /// in the vm as ctor-instant + one offset delta). Gaps resolve identically either way.
    pub fn utc_from_local_pick(&self, year: i64, month: i64, day: i64, hh: i64, mi: i64, ss: i64, second: bool) -> i64 {
        let wall = days_from_civil(year, month, day) * DAY_MS + (hh * 3600 + mi * 60 + ss) * 1000;
        // Distinct offsets this zone can ever show (table ∪ POSIX std/dst).
        let mut offs: Vec<i64> = Vec::new();
        for t in &self.tt {
            let o = t.gmtoff as i64;
            if !offs.contains(&o) {
                offs.push(o);
            }
        }
        if let Some(p) = &self.posix {
            for o in [p.std_offset(), p.dst.map_or(p.std_offset(), |d| d.off)] {
                if !offs.contains(&o) {
                    offs.push(o);
                }
            }
        }
        let mut best: Option<i64> = None;
        for o in &offs {
            let cand = wall - o * 1000;
            if self.offset_sec_at_ms(cand) == *o {
                best = Some(match best {
                    Some(b) if !second => b.min(cand), // overlap -> earlier instant (V8)
                    Some(b) => b.max(cand),
                    None => cand,
                });
            }
        }
        if let Some(t) = best {
            return t;
        }
        // Gap: no offset is self-consistent. JS keeps the pre-transition offset, i.e. the wall
        // clock moves forward by the gap. Find the spring-forward transition whose gap contains
        // `wall` — explicit transitions first, then the POSIX tail's yearly pair.
        if let Some(pre) = self.gap_pre_offset(wall) {
            return wall - pre * 1000;
        }
        wall - self.offset_sec_at_ms(wall) * 1000 // unreachable in tzdata; deterministic fallback
    }

    /// If `wall` falls inside a gap (a transition where the offset *increases*, whose wall-time
    /// span [T+pre, T+post) it lies in), return that transition's pre-transition offset.
    fn gap_pre_offset(&self, wall: i64) -> Option<i64> {
        if !self.trans.is_empty() {
            let guess = self.trans_before(wall.div_euclid(1000)).map_or(0, |i| i + 1);
            for i in guess.saturating_sub(1)..=(guess + 1).min(self.trans.len() - 1) {
                let pre = self.tt_before(i).gmtoff as i64;
                let post = self.tt_at_idx(i).gmtoff as i64;
                if post > pre {
                    let lo = self.trans[i] * 1000 + pre * 1000;
                    let hi = self.trans[i] * 1000 + post * 1000;
                    if wall >= lo && wall < hi {
                        return Some(pre);
                    }
                }
            }
        }
        // Past the last transition (or an all-footer zone): check the POSIX rule's yearly pair.
        // The spring-forward (offset-increasing) transition is the start rule in normal zones
        // and the END rule in negative-savings zones (Dublin), so test both directions.
        let p = self.posix.as_ref()?;
        let d = p.dst?;
        let y0 = civil_from_days(wall.div_euclid(DAY_MS)).0; // wall year; ±1 covers southern wrap
        for y in [y0 - 1, y0, y0 + 1] {
            for (su, pre, post) in self.posix_transitions(p, d, y) {
                if post > pre {
                    let lo = su * 1000 + pre * 1000;
                    let hi = su * 1000 + post * 1000;
                    if wall >= lo && wall < hi {
                        return Some(pre);
                    }
                }
            }
        }
        None
    }

    /// The two POSIX tail transitions in local year `y` as (utc_sec, offset-before, offset-after).
    fn posix_transitions(&self, p: &PosixTz, d: super::posix::DstPart, y: i64) -> [(i64, i64, i64); 2] {
        let jan1 = days_from_civil(y, 1, 1);
        let su = jan1 * 86_400 + p.rule_day(d.start.rule, y) * 86_400 + d.start.time - p.std_offset();
        let eu = jan1 * 86_400 + p.rule_day(d.end.rule, y) * 86_400 + d.end.time - d.off;
        [(su, p.std_offset(), d.off), (eu, d.off, p.std_offset())]
    }

    // ---- the four wall-clock helpers the day-popup port needs (JS startOfDay/addDays/getHours)
    /// `startOfDay(ms)` = `new Date(d.getFullYear(), d.getMonth(), d.getDate())`.
    pub fn start_of_day_ms(&self, epoch_ms: i64) -> i64 {
        let l = self.local(epoch_ms);
        self.utc_from_local(l.year, l.month as i64, l.day as i64, 0, 0, 0)
    }

    /// `addDays(d, n)` = `new Date(y, m, d + n)` from the calendar day of `d`.
    pub fn add_days_ms(&self, epoch_ms: i64, n: i64) -> i64 {
        let l = self.local(epoch_ms);
        let z = days_from_civil(l.year, l.month as i64, l.day as i64) + n;
        let (y, m, dd) = civil_from_days(z);
        self.utc_from_local(y, m as i64, dd as i64, 0, 0, 0)
    }

    /// `getHours() * 60 + getMinutes()`.
    pub fn minutes_of_day(&self, epoch_ms: i64) -> i64 {
        let l = self.local(epoch_ms);
        (l.hour as i64) * 60 + l.min as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utc_zone() {
        let z = Zone::utc();
        assert_eq!(z.offset_sec_at_ms(0), 0);
        assert_eq!(z.local(0).year, 1970);
        assert_eq!(z.utc_from_local(1970, 1, 1, 0, 0, 0), 0);
    }
    #[test]
    fn named_zones_load() {
        for n in ["America/Chicago", "UTC", "Europe/Dublin", "Pacific/Chatham", "Asia/Kathmandu"] {
            assert_eq!(Zone::load_named(n).name(), n);
        }
    }
    /// FX39: the device zone is memoised per SPEC, and the memo answers with the same table the
    /// loader would have parsed. Switching the spec re-parses (a `TZ` change MUST take effect);
    /// switching back is served from the memo again.
    #[test]
    fn the_default_zone_memo_is_keyed_by_the_spec() {
        let a = Zone::zone_for("America/Chicago");
        let b = Zone::zone_for("Europe/Dublin");
        assert_eq!((a.name(), b.name()), ("America/Chicago", "Europe/Dublin"));
        // a second Chicago is the memo: same table, same rule at a transition boundary
        let a2 = Zone::zone_for("America/Chicago");
        assert_eq!((a2.name(), a2.trans.len(), a2.tt.len()), (a.name(), a.trans.len(), a.tt.len()));
        assert_eq!(a2.local(1_781_499_600_000), a.local(1_781_499_600_000));
        // and it is the SAME answer the un-memoised loader gives
        let fresh = Zone::load_named("America/Chicago");
        assert_eq!((fresh.name(), fresh.trans.len()), (a2.name(), a2.trans.len()));
        let t0 = std::time::Instant::now();
        let mut n = 0i64;
        for _ in 0..1_000 { n += Zone::load_default().offset_sec_at_ms(1_781_499_600_000); }
        println!("FX39-TZ 1000 load_default = {:?} ({n})", t0.elapsed());
        assert_eq!(Zone::load_default().name(), Zone::load_default().name());
    }

    #[test]
    fn chicago_mirrors_tz_rules() {
        // 2026-06-15 00:00 CDT = 05:00Z; wall 02:30 on 2026-03-08 (gap) -> 03:30 CDT = 08:30Z;
        // wall 01:30 on 2026-11-01 (overlap) -> CDT (earlier) = 06:30Z.
        let z = Zone::load_named("America/Chicago");
        assert_eq!(z.offset_sec_at_ms(1_781_499_600_000), -5 * 3600);
        assert_eq!(z.utc_from_local(2026, 3, 8, 2, 30, 0), 1_772_958_600_000); // 2026-03-08T08:30Z
        assert_eq!(z.utc_from_local(2026, 11, 1, 1, 30, 0), 1_793_514_600_000); // 2026-11-01T06:30Z (CDT pass, earlier instant)
        assert_eq!(z.minutes_of_day(1_793_518_200_000), 90); // 01:30 CST second pass (07:30Z)
    }
}
