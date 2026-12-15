//! F3a2 — read the ACTIVE THEME out of `config/config.local.js` (the file 1.5.26's own
//! `checkTheme`/`applyTheme` read, `app/ui/js/config-runtime.js:49-78`: the boot loop calls
//! `checkTheme()` from `visualMinute` every 60 s, `boot.js:122`). The native data load fetches
//! `/config/config.local.js` with the same loader cadence as every other source
//! (`frame.rs` respawns the loader at the calendar/weather refresh boundaries), so a theme change
//! lands with the next data load.
//!
//! The parser is deliberately NOT a JS engine: `config.local.js` on a real device is a small
//! object literal the user hand-edits, and it contains PRIVATE home data (coordinates, places).
//! This module extracts ONLY the `theme:` string value and nothing else — never echo the rest of
//! the file, and keep all fixtures/tests synthetic.
//!
//! One shared scanner ([`scan_key`]) serves three keys — `theme`, `demoMode`
//! (`config-runtime.js:99-101`) and `pauseWhileOpen` (`config-defaults.js:89`) — with these rules:
//! * a key must be an object KEY (a bare word not preceded by an identifier byte, `$` or `.`)
//!   followed by `:`; comments and string literals are skipped, so a decoy inside either is data.
//! * the LAST occurrence wins (an object literal keeps its last duplicate key; a hand-written
//!   `}; window.DASHBOARD_LOCAL = {...}` re-assignment also wins by position).
//! * no match = `None`; `theme` additionally rejects a value that is not a quoted string, and
//!   anything longer than 64 bytes (a typo'd blob). The caller maps an unknown slug to `basic`.

/// Max theme-name length we will accept (1.5.26 names are short slugs; longer is a typo).
const MAX_NAME: usize = 64;

/// Walk `text` for `key` used as a KEY (`key:`), calling `on_value(b, i)` with `i` at the value
/// token (whitespace/comments after the colon are left to the reader). Comments and string
/// literals are skipped wholesale, and an identifier only counts as the key when the byte before it
/// is not an identifier char, `$` or `.` — so `themeColor`, `mytheme` and `obj.theme` are not
/// `theme`. Every caller keeps the LAST occurrence (a hand-written re-assignment wins, like the
/// browser applying `Object.assign` in order).
fn scan_key(text: &str, key: &str, mut on_value: impl FnMut(&[u8], usize)) {
    let b = text.as_bytes();
    let mut i = 0usize;
    let mut prev: Option<u8> = None; // last non-whitespace byte before the current token
    while i < b.len() {
        match b[i] {
            b'/' if i + 1 < b.len() && b[i + 1] == b'/' => {
                i += 2;
                while i < b.len() && b[i] != b'\n' { i += 1; }
            }
            b'/' if i + 1 < b.len() && b[i + 1] == b'*' => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
                i = (i + 2).min(b.len());
            }
            q @ (b'\'' | b'"' | b'`') => {
                // skip string literals wholesale (they can contain `theme:` text)
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' { i += 2; continue; }
                    if b[i] == q { i += 1; break; }
                    i += 1;
                }
                prev = Some(q);
            }
            _ => {
                // identifier token start?
                if is_ident_start(b[i]) && !prev.is_some_and(|p| is_ident_cont(p) || p == b'$' || p == b'.') {
                    let s = i;
                    let mut e = i;
                    while e < b.len() && is_ident_cont(b[e]) { e += 1; }
                    if &text[s..e] == key {
                        // next non-comment, non-whitespace byte must be ':'
                        if let Some((_colon, ni)) = scan_to(b, e, b':') { on_value(b, ni); }
                    }
                    prev = Some(b[e - 1]);
                    i = e;
                } else {
                    if !b[i].is_ascii_whitespace() { prev = Some(b[i]); }
                    i += 1;
                }
            }
        }
    }
}

/// Extract the `theme` string from the text of `config.local.js`. Returns `None` when the file
/// has no usable `theme` key. PRIVACY: the returned value is only ever a slug; nothing else
/// from the text is retained.
pub fn parse_theme_name(text: &str) -> Option<String> {
    let mut last: Option<String> = None;
    scan_key(text, "theme", |b, ni| {
        if let Some((_end, name)) = quoted_at(b, ni)
            && name.len() <= MAX_NAME { last = Some(name); }
    });
    last.filter(|s| !s.trim().is_empty())
}

/// Extract `demoMode` from the text of `config.local.js` (`config-runtime.js:99-101`:
/// `if(L.demoMode!==undefined){ CONFIG.demoMode=!!L.demoMode; … }`). `None` = the key is absent,
/// which is exactly the branch where 1.5.26 leaves `CONFIG.demoMode` unset and the html class
/// untouched; `Some(v)` = the JS truthiness of the value.
///
/// Tolerances mirror [`parse_theme_name`] (comments and string literals skipped, LAST duplicate
/// key wins) and the value is read as JS truthiness: `true`/`!0`/non-zero numbers/non-empty
/// strings are ON, `false`/`!1`/`0`/`null`/`undefined`/an empty string are OFF. Unquoted
/// NON-literal values (`demoMode: someFlag`) are OFF too — the value is not known at parse time,
/// so the deterministic choice is the shipped resting state.
pub fn parse_demo_mode(text: &str) -> Option<bool> {
    let mut last: Option<bool> = None;
    scan_key(text, "demoMode", |b, ni| {
        if let Some(v) = js_truthy_at(b, ni) { last = Some(v); }
    });
    last
}

/// Extract `pauseWhileOpen` from the text of `config.local.js` (`config-defaults.js:89` ships
/// `true`; `config-runtime.js:73-87` copies the key at `:83`). The JS gates with
/// `CONFIG.pauseWhileOpen !== false` (`clock.js:26`, `messages-core.js:276`,
/// `map-interactive.js:22`), so ONLY the boolean literal `false` turns the feature off — `0`,
/// `null`, `"false"` and an unquoted identifier all leave it ON. `None` = the key is absent and
/// the caller keeps the shipped `true`.
pub fn parse_pause_while_open(text: &str) -> Option<bool> {
    let mut last: Option<bool> = None;
    scan_key(text, "pauseWhileOpen", |b, ni| last = Some(!literal_false_at(b, ni)));
    last
}

/// Is the value token at `i` the boolean literal `false`? Whitespace/comments before it are
/// skipped; anything else — `true`, `0`, `!1`, `"false"`, `someFlag`, `falsey` — is not.
fn literal_false_at(b: &[u8], mut i: usize) -> bool {
    loop {
        match b.get(i) {
            None => return false,
            Some(&c) if c.is_ascii_whitespace() => i += 1,
            Some(&c) if c == b'/' && i + 1 < b.len() && (b[i + 1] == b'/' || b[i + 1] == b'*') => {
                i += 2;
                if b[i - 1] == b'*' {
                    while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
                    i = (i + 2).min(b.len());
                } else {
                    while i < b.len() && b[i] != b'\n' { i += 1; }
                }
            }
            Some(_) => break,
        }
    }
    b[i..].starts_with(b"false") && !b.get(i + 5).is_some_and(|&c| is_ident_cont(c))
}

/// JS truthiness of the value token starting at `i` (whitespace/comments skipped): `true`/`!0`/
/// a non-zero number/a non-empty quoted string = `Some(true)`; `false`/`!1`/`0`/`null`/
/// `undefined`/an empty string = `Some(false)`; anything else (an identifier, `NaN`, a call) =
/// `None`, which the caller leaves as "no answer".
fn js_truthy_at(b: &[u8], mut i: usize) -> Option<bool> {
    loop {
        match b.get(i) {
            None => return None,
            Some(&c) if c.is_ascii_whitespace() => i += 1,
            Some(&c) if c == b'/' && i + 1 < b.len() && (b[i + 1] == b'/' || b[i + 1] == b'*') => {
                i += 2;
                if b[i - 1] == b'*' {
                    while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
                    i = (i + 2).min(b.len());
                } else {
                    while i < b.len() && b[i] != b'\n' { i += 1; }
                }
            }
            Some(_) if matches!(b[i], b'\'' | b'"' | b'`') => {
                // A non-empty string is truthy in JS; `quoted_at` trims, so a whitespace-only
                // literal reads as OFF (the only value the trim can lose).
                let (_, s) = quoted_at(b, i)?;
                return Some(!s.is_empty());
            }
            Some(c) if c.is_ascii_digit() || *c == b'-' || *c == b'+' || *c == b'.' => {
                let mut e = i;
                while e < b.len() && (b[e].is_ascii_digit() || matches!(b[e], b'.' | b'-' | b'+' | b'e' | b'E')) { e += 1; }
                let n = std::str::from_utf8(&b[i..e]).ok()?.trim().parse::<f64>().ok()?;
                return Some(n != 0.0 && !n.is_nan());
            }
            Some(b'!') => return js_truthy_at(b, i + 1).map(|v| !v),
            Some(_) => {
                let s = i;
                let mut e = i;
                while e < b.len() && is_ident_cont(b[e]) { e += 1; }
                return match text_word(&b[s..e]).as_str() {
                    "true" => Some(true),
                    "false" | "null" | "undefined" | "NaN" => Some(false),
                    _ => None,
                };
            }
        }
    }
}

fn text_word(w: &[u8]) -> String { String::from_utf8_lossy(w).to_string() }

fn is_ident_start(c: u8) -> bool { c.is_ascii_alphabetic() || c == b'_'
}
fn is_ident_cont(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'$' }

/// From `from`, skip whitespace/comments until `needle`; returns (needle index, next index)
/// — or None if some other byte (a token) shows up first.
fn scan_to(b: &[u8], mut i: usize, needle: u8) -> Option<(usize, usize)> {
    loop {
        match b.get(i) {
            None => return None,
            Some(&c) if c.is_ascii_whitespace() => i += 1,
            Some(&c) if c == b'/' && i + 1 < b.len() && (b[i + 1] == b'/' || b[i + 1] == b'*') => {
                i += 2;
                if b[i - 1] == b'*' {
                    while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
                    i += 2;
                } else {
                    while i < b.len() && b[i] != b'\n' { i += 1; }
                }
            }
            Some(&c) if c == needle => return Some((i, i + 1)),
            Some(_) => return None,
        }
    }
}

/// If position `i` (after optional ws/comments) starts a quoted string, return (end index,
/// unescaped contents). `theme: basic` (unquoted) is NOT accepted — 1.5.26 always quotes it.
fn quoted_at(b: &[u8], mut i: usize) -> Option<(usize, String)> {
    loop {
        match b.get(i) {
            None => return None,
            Some(&c) if c.is_ascii_whitespace() => i += 1,
            Some(&q @ (b'\'' | b'"' | b'`')) => {
                let mut s = String::new();
                i += 1;
                while i < b.len() {
                    match b[i] {
                        b'\\' if i + 1 < b.len() => {
                            let e = match b[i + 1] {
                                b'n' => '\n', b't' => '\t', b'r' => '\r',
                                o => o as char, // \\ \" \' \` \x -> x
                            };
                            s.push(e);
                            i += 2;
                        }
                        c if c == q => {
                            return Some((i + 1, s.trim().to_string()));
                        }
                        _ => { s.push(b[i] as char); i += 1; }
                    }
                }
                return None; // unterminated
            }
            Some(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_demo_mode, parse_pause_while_open, parse_theme_name};

    #[test]
    fn plain_double_quoted() {
        let js = "window.DASHBOARD_LOCAL = { theme: \"thanksgiving\" };";
        assert_eq!(parse_theme_name(js).as_deref(), Some("thanksgiving"));
    }
    #[test]
    fn single_quoted_and_spacing() {
        let js = "window.DASHBOARD_LOCAL = {\n  lat: 41.9 ,\n  theme\t:\t'spooky'\n};";
        assert_eq!(parse_theme_name(js).as_deref(), Some("spooky"));
    }
    #[test]
    fn template_literal() {
        let js = "var C = { theme: `retro80s` }";
        assert_eq!(parse_theme_name(js).as_deref(), Some("retro80s"));
    }
    #[test]
    fn line_comment_not_value() {
        let js = "// theme: decoy\nwindow.DASHBOARD_LOCAL = { theme: \"basic\" };";
        assert_eq!(parse_theme_name(js).as_deref(), Some("basic"));
    }
    #[test]
    fn block_comment_around_colon() {
        let js = "const C={ theme /* c */ : 'winter' };";
        assert_eq!(parse_theme_name(js).as_deref(), Some("winter"));
    }
    #[test]
    fn comment_inside_string_preserved() {
        let js = "const u = \"http://x/theme: nope\", C = { theme: \"aurora\" };";
        assert_eq!(parse_theme_name(js).as_deref(), Some("aurora"));
    }
    #[test]
    fn missing_key_is_none() {
        let js = "window.DASHBOARD_LOCAL = { lat: 41.9, lon: -87.6 };";
        assert_eq!(parse_theme_name(js), None);
    }
    #[test]
    fn empty_file_is_none() { assert_eq!(parse_theme_name(""), None); }
    #[test]
    fn last_duplicate_wins() {
        let js = "window.DASHBOARD_LOCAL = { theme: \"a\" };\nwindow.DASHBOARD_LOCAL = { theme: 'b' };";
        assert_eq!(parse_theme_name(js).as_deref(), Some("b"));
    }
    #[test]
    fn substring_themes_not_matched() {
        // `themeColor` / `theme2` / `.theme` are not the `theme` key
        let js = "const c = { themeColor: \"red\", mytheme: \"x\", obj.theme = \"y\"; };";
        assert_eq!(parse_theme_name(js), None);
    }
    #[test]
    fn unquoted_value_not_accepted() {
        let js = "window.DASHBOARD_LOCAL = { theme: someVar };";
        assert_eq!(parse_theme_name(js), None);
    }
    #[test]
    fn empty_value_is_none() {
        let js = "window.DASHBOARD_LOCAL = { theme: '' };";
        assert_eq!(parse_theme_name(js), None);
    }
    #[test]
    fn escaped_quote_in_value() {
        let js = r#"window.DASHBOARD_LOCAL = { theme: "soft\"morning" };"#;
        assert_eq!(parse_theme_name(js).as_deref(), Some("soft\"morning"));
    }
    #[test]
    fn privacy_only_the_name_is_taken() {
        // The device file carries home coordinates; nothing but the slug is returned.
        let js = "window.DASHBOARD_LOCAL = { homeName: \"Secret House\", lat: 41.12345, lon: -87.65432, theme: \"thanksgiving\" };";
        let got = parse_theme_name(js).unwrap();
        assert_eq!(got, "thanksgiving");
        // the parser never returns anything containing the coordinates / names
        assert!(!got.contains("41.") && !got.contains("Secret"));
    }

    #[test]
    fn demo_mode_absent_is_none() {
        assert_eq!(parse_demo_mode(""), None);
        assert_eq!(parse_demo_mode("window.DASHBOARD_LOCAL = { lat: 41.9, theme: \"basic\" };"), None);
        // `demoMode` in a comment or a string literal is not the key.
        assert_eq!(parse_demo_mode("// demoMode: true\nconst s = \"demoMode: true\";"), None);
    }
    #[test]
    fn demo_mode_js_truthiness() {
        for on in ["true", "!0", "1", "-2", "\"yes\"", "'1'"] {
            let js = format!("window.DASHBOARD_LOCAL = {{ demoMode: {on} }};");
            assert_eq!(parse_demo_mode(&js), Some(true), "{js}");
        }
        for off in ["false", "!1", "0", "null", "undefined", "\"\""] {
            let js = format!("window.DASHBOARD_LOCAL = {{ demoMode: {off} }};");
            assert_eq!(parse_demo_mode(&js), Some(false), "{js}");
        }
        // An identifier value is not a literal: no answer (the resting state).
        assert_eq!(parse_demo_mode("const C = { demoMode: someFlag };"), None);
    }
    #[test]
    fn demo_mode_last_duplicate_wins() {
        let js = "window.DASHBOARD_LOCAL = { demoMode: false };\nwindow.DASHBOARD_LOCAL = { demoMode: true };";
        assert_eq!(parse_demo_mode(js), Some(true));
        let js2 = "window.DASHBOARD_LOCAL = { demoMode: true };\nwindow.DASHBOARD_LOCAL = { demoMode: 0 };";
        assert_eq!(parse_demo_mode(js2), Some(false));
    }
    #[test]
    fn demo_mode_key_must_be_a_key() {
        // `demoModeOn` / `obj.demoMode` are not the key; a comment between key and colon is fine.
        assert_eq!(parse_demo_mode("const c = { demoModeOn: true };"), None);
        assert_eq!(parse_demo_mode("window.DASHBOARD_LOCAL = { demoMode /* c */ : true };"), Some(true));
    }

    #[test]
    fn pause_while_open_absent_is_none() {
        assert_eq!(parse_pause_while_open(""), None);
        assert_eq!(parse_pause_while_open("window.DASHBOARD_LOCAL = { lat: 41.9, theme: \"basic\" };"), None);
        // decoys in a comment / a string are not the key; nor is a longer identifier or a member
        assert_eq!(parse_pause_while_open("// pauseWhileOpen: false\nconst s = \"pauseWhileOpen: false\";"), None);
        assert_eq!(parse_pause_while_open("const c = { pauseWhileOpenOn: false };"), None);
        assert_eq!(parse_pause_while_open("const c = { cfg.pauseWhileOpen = false };"), None);
    }

    #[test]
    fn pause_while_open_only_the_literal_false_disables_it() {
        // `CONFIG.pauseWhileOpen !== false` (`clock.js:26`): these all leave it ON
        for js in [
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: true };",
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: 0 };",
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: !1 };",
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: null };",
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: \"false\" };",
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: someFlag };",
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: falsey };",
        ] {
            assert_eq!(parse_pause_while_open(js), Some(true), "{js}");
        }
        // … and only the plain literal turns it off, whatever the spacing/comments around it
        for js in [
            "window.DASHBOARD_LOCAL = { pauseWhileOpen: false };",
            "const C = { pauseWhileOpen /* off */ :\n  false\n};",
            "const C = { pauseWhileOpen:false};",
        ] {
            assert_eq!(parse_pause_while_open(js), Some(false), "{js}");
        }
    }

    #[test]
    fn pause_while_open_last_assignment_wins() {
        let on = "window.DASHBOARD_LOCAL = { pauseWhileOpen: false };\nwindow.DASHBOARD_LOCAL = { pauseWhileOpen: true };";
        let off = "window.DASHBOARD_LOCAL = { pauseWhileOpen: true };\nwindow.DASHBOARD_LOCAL = { pauseWhileOpen: false };";
        assert_eq!(parse_pause_while_open(on), Some(true));
        assert_eq!(parse_pause_while_open(off), Some(false));
    }
}
