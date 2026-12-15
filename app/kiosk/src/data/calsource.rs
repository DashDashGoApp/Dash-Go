//! FX16 — the Calendar Manager's SOURCE IDENTITY, mirroring the Go server's own
//! `calendar.SourceIdentity` (`app/internal/calendar/manifest.go:26-39`), and the join the
//! Calendar Manager page needs because of it.
//!
//! The 1.5.26 web UI joined `calendars[].url` against `privateCalendars.selected[].source` with
//! exact string equality (`ctrlCalendarManagerEnrichRows`, `control-calendars.js:157-171`). That
//! join is WRONG against the server's real document, because the two sides are canonicalised
//! differently:
//! * `calendars[].url` is `SourceIdentity(url)` (`/api/calendars/manage`) — TRIM, strip a leading
//!   `./`, `filepath.Clean` for a `calendars/`-relative source, and **lowercase**;
//! * `selected[].source` is `privateCalendarSource(name, color, tag)` —
//!   `calendars/<name>.<color>.<tag>.ics` built from the vdirsyncer map's own `name` field, in its
//!   ORIGINAL case, and never lowercased.
//!
//! So a calendar whose map name has any capital (`calendars/Home.1a2b3c.4d5e6f.ics`) never joined
//! its own manager row, `privateSelected` stayed false, and the summary read
//! `… · 0 two-way synced` while the private section showed the calendars as un-registered. The
//! household reported exactly that ("0 two-way sync … but I believe the Go should be two way
//! synced"). Identity comparison fixes the summary, the row badges and the writeback registration
//! lookup at once.

/// The Go server's `SourceIdentity`: trim, drop a leading `./`, `filepath.Clean` a `calendars/`- or
/// `calendar/`-relative path, then lowercase the whole value.
pub fn source_identity(url: &str) -> String {
    let value = url.trim();
    if value.is_empty() {
        return String::new();
    }
    let local = value.strip_prefix("./").unwrap_or(value);
    let lower = local.to_lowercase();
    let cleaned = if lower.starts_with("calendars/") || lower.starts_with("calendar/") { clean(local) } else { local.to_string() };
    cleaned.to_lowercase()
}

/// `filepath.Clean` for a slash path: collapse `//`, drop `.` elements, resolve `..`, no trailing
/// separator. (The kiosk only ever sees relative, slash-separated calendar sources.)
fn clean(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

/// True when two calendar sources name the same calendar (`SourceIdentity` equality).
pub fn same_source(a: &str, b: &str) -> bool {
    source_identity(a) == source_identity(b)
}

/// The manager's rows as `(identity, enabled)`, normalised ONCE — FX43.
///
/// A join written as `rows.iter().find(|r| same_source(&r.url, &source))` re-normalises BOTH sides
/// for every pair, so a page with 14 rows and 2 selected private calendars pays ~28 × (2 lowercase
/// + a `clean` Vec + a join) ≈ 230 allocations per build, twice per build (the measuring pass and
/// the paint pass). The identities do not depend on the pair, so they are resolved once here and the
/// join is a string compare.
pub fn row_identities<'a>(rows: impl Iterator<Item = (&'a str, bool)>) -> Vec<(String, bool)> {
    rows.map(|(url, enabled)| (source_identity(url), enabled)).collect()
}

/// [`row_identities`]' join: the `enabled` flag of the FIRST row whose identity equals
/// `source`'s — the same row `rows.iter().find(|r| same_source(&r.url, source))` picked, because
/// `same_source` is exactly identity equality.
pub fn enabled_for(rows: &[(String, bool)], source: &str) -> Option<bool> {
    let id = source_identity(source);
    rows.iter().find(|(identity, _)| *identity == id).map(|(_, enabled)| *enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_lowercases_and_cleans_like_the_go_server() {
        assert_eq!(source_identity(" calendars/Home.1A2B3C.4d5e6f.ics "), "calendars/home.1a2b3c.4d5e6f.ics");
        assert_eq!(source_identity("./calendars/work.ics"), "calendars/work.ics");
        assert_eq!(source_identity("calendars//work.ics"), "calendars/work.ics");
        assert_eq!(source_identity("calendars/./work.ics"), "calendars/work.ics");
        assert_eq!(source_identity("/some/Other.ics"), "/some/other.ics");
        assert_eq!(source_identity(""), "");
        assert!(same_source("calendars/Home.7a.81.ics", "calendars/home.7a.81.ics"));
        assert!(!same_source("calendars/home.1.2.ics", "calendars/work.1.2.ics"));
    }

    /// FX43: the precomputed join answers exactly what the per-pair `same_source` scan answered —
    /// for every spelling the two sides of the manager document can carry (case, `./`, doubled
    /// slashes, `.`/`..` elements, surrounding space, the empty source) and for a source that
    /// matches no row. The oracle is the ORIGINAL expression, kept here verbatim.
    #[test]
    fn precomputed_row_identities_pick_the_same_row() {
        let rows = [
            ("calendars/Chore-Wheel.7f.c4.c4.ics", true),
            ("calendars/maintenance.ics", false),
            ("./calendars/Home.1a2b3c.4d5e6f.ics", true),
            ("calendars//Work.7a8b9c.0d1e2f.ics", false),
            ("calendars/./Local.1.2.ics", true),
            ("", true),
        ];
        let ids = row_identities(rows.iter().map(|(u, e)| (*u, *e)));
        let oracle = |src: &str| rows.iter().find(|(url, _)| same_source(url, src)).map(|(_, e)| *e);
        for src in [
            "calendars/home.1a2b3c.4d5e6f.ics",
            "calendars/HOME.1A2B3C.4d5e6f.ics",
            " ./calendars/Work.7a8b9c.0d1e2f.ics ",
            "calendars/work.7a8b9c.0d1e2f.ics",
            "calendars/../calendars/local.1.2.ics",
            "calendars/chore-wheel.7f.c4.c4.ics",
            "calendars/maintenance.ics",
            "calendars/nothing-matches.ics",
            "",
            "   ",
        ] {
            assert_eq!(enabled_for(&ids, src), oracle(src), "source {src:?}");
        }
        // The fixture really exercises both answers and a miss (a join that always returned `None`
        // or always `Some(true)` would pass a table of one).
        let answers: Vec<Option<bool>> = ["calendars/chore-wheel.7f.c4.c4.ics", "calendars/maintenance.ics", "calendars/nothing-matches.ics"]
            .iter().map(|s| enabled_for(&ids, s)).collect();
        assert_eq!(answers, vec![Some(true), Some(false), None]);
    }
}
