//! `collate` — JS `String.prototype.localeCompare` (no locale) replayed for the strings Dash-Go
//! can show in agenda titles / stable keys. Gate: `tests/layout_agenda.rs` compares the sign of
//! `js_compare` against the WebKit column of `fixtures/layout/agenda_collate.json` — 34,729 pairs
//! recorded inside dg-webkit:2.52.6 (WebKitGTK/JSC 2.52.6 + libicu76 76.1 = the dev device's engine,
//! LANG=en_US.UTF-8, resolved collator locale en-US == CLDR root for this corpus). Shell node
//! 26.8.1 (ICU 78.3) agrees with WebKit on every pair; the *container's own C/POSIX default*
//! (`en-US-u-va-posix`) does NOT (case-folded garbage) and must never be used to record.
//!
//! Model (validated 100%): three collation levels over per-code-point weight tuples, each level
//! compared across the WHOLE string before the next level runs, and an unfinished comparison is
//! settled by string length at every level (extra primary weights win at primary — "ab" > "à").
//!   - primary   tabled order: space `_ - – — , ; : ! ? . · quotes brackets @ * / \ & # % ` ^ +
//!     < = > | ~, then EMOJI (each with its own primary in code-point order, between `~` and `$`),
//!     then `$`, then digits 0-9, then Latin base letters a-z. Punctuation is NOT ignorable.
//!   - secondary accents (acute < grave < circumflex < ring < diaeresis < tilde < stroke per base,
//!     DUCET-style ranks), plus the ß→ss / æ→ae expansions' secondary mark (so "ß" > "ss").
//!   - tertiary  case only: lowercase before uppercase.
//! KNOWN LIMITS (documented, unproven territory — the comparator falls back to code-point order
//! in a block class and orders the classes as proven by the corpus probes):
//!   * Hangul/CJK: intra-block order is code-point order (CLDR uses radical/stroke order), class
//!     positions Hangul < CJK proven only by the 한/한국/日/文/中文/日本 probes; CJK PUNCTUATION
//!     (「 U+300C etc.) sorts with the bracket class in CLDR, here with CJK — out of corpus.
//!   * Everything else untabled (Greek, Arabic, Hiragana/Katakana, ZWJ emoji sequences, combining
//!     marks after a base, NFC-decomposed input, private use) falls into a catch-all class after
//!     CJK in code-point order. Dash-Go titles are Latin/digit/punct/emoji, which are tabled.
//!   * JS compares UTF-16 code units; we compare code points (identical for BMP text; astral
//!     surrogates pair up identically for the tabled emoji classes).

const SC: i32 = 200_000; // primary slot scale: the emoji span (< 0x1FB00) fits one slot

#[inline]
fn letter_primary(b: u8) -> i32 {
    50 * SC + 100 * (b - b'a') as i32
}

/// `PUNCT_LIST` order = the recorded root-collation primary order (see agenda_collate.json).
fn punct_primary(c: char) -> Option<i32> {
    const LIST: &[char] = &[
        ' ', '_', '-', '–', '—', ',', ';', ':', '!', '?', '.', '·', '\'', '\u{2018}', '\u{2019}', '"', '\u{201e}', '(', ')', '[',
        ']', '{', '}', '@', '*', '/', '\\', '&', '#', '%', '`', '^', '+', '<', '=', '>', '|', '~', '$',
    ];
    LIST.iter().position(|x| *x == c).map(|i| (i as i32 + 1) * SC)
}

fn digit_primary(c: char) -> Option<i32> {
    c.is_ascii_digit().then(|| (40 + (c as i32 - '0' as i32)) * SC)
}

/// Secondary accent ranks, precomposed-only (same primary as the base letter).
fn accent(c: char) -> Option<(char, i32)> {
    const T: &[(char, char, i32)] = &[
        ('á', 'a', 2), ('à', 'a', 3), ('â', 'a', 4), ('å', 'a', 5), ('ä', 'a', 6), ('ã', 'a', 7),
        ('é', 'e', 2), ('è', 'e', 3), ('ê', 'e', 4), ('ë', 'e', 5),
        ('í', 'i', 2), ('ì', 'i', 3), ('î', 'i', 4), ('ï', 'i', 5),
        ('ó', 'o', 2), ('ò', 'o', 3), ('ô', 'o', 4), ('ö', 'o', 5), ('õ', 'o', 6), ('ø', 'o', 7),
        ('ú', 'u', 2), ('ù', 'u', 3), ('û', 'u', 4), ('ü', 'u', 5),
        ('ñ', 'n', 2), ('ç', 'c', 2),
    ];
    let lc = c.to_lowercase().next()?;
    T.iter().find(|(k, _, _)| *k == lc).map(|(_, base, sec)| (*base, *sec))
}

/// DUCET expansions: primary of the two-letter sequence + a secondary mark (proven "ß" > "ss").
fn expansion(c: char) -> Option<&'static [char; 2]> {
    match c {
        'ß' => Some(&['s', 's']),
        'æ' | 'Æ' => Some(&['a', 'e']),
        _ => None,
    }
}

#[inline]
fn is_emoji(c: char) -> bool {
    let o = c as u32;
    (0x1F000..=0x1FAFF).contains(&o) || o == 0x2B50 || (0x2600..=0x27BF).contains(&o) || (0xFE00..=0xFE0F).contains(&o)
}

/// One collation weight tuple. Case is tertiary (2 = uppercase, like ICU's tertiary case masks).
#[derive(Clone, Copy)]
struct W {
    p: i32,
    s: i32,
    t: i32,
}

fn weights(s: &str, buf: &mut Vec<W>) {
    for c in s.chars() {
        let up = c.is_uppercase();
        if let Some(exp) = expansion(c) {
            for e in exp.iter() {
                buf.push(W { p: letter_primary(*e as u8), s: 2, t: if up { 2 } else { 1 } });
            }
            continue;
        }
        if let Some(p) = punct_primary(c) {
            buf.push(W { p, s: 0, t: 1 });
            continue;
        }
        if let Some(p) = digit_primary(c) {
            buf.push(W { p, s: 0, t: 1 });
            continue;
        }
        if let Some((base, sec)) = accent(c) {
            buf.push(W { p: letter_primary(base as u8), s: sec, t: if up { 2 } else { 1 } });
            continue;
        }
        if c.is_ascii_lowercase() {
            buf.push(W { p: letter_primary(c as u8), s: 0, t: 1 });
            continue;
        }
        if c.is_ascii_uppercase() {
            buf.push(W { p: letter_primary((c as u8) + b'a' - b'A'), s: 0, t: 2 });
            continue;
        }
        let o = c as u32;
        if is_emoji(c) {
            // Each emoji keeps its own primary (code-point order) in the `~`..`$` slot.
            buf.push(W { p: 38 * SC + o as i32, s: 0, t: 1 });
            continue;
        }
        if (0x1100..=0x11FF).contains(&o) || (0xA960..=0xA97F).contains(&o) || (0xAC00..=0xD7A3).contains(&o) {
            buf.push(W { p: 100_000_000 + o as i32, s: 0, t: 1 }); // Hangul class (fallback, see module docs)
            continue;
        }
        if (0x3040..=0x9FFF).contains(&o) || (0x3400..=0x4DBF).contains(&o) || (0xF900..=0xFAFF).contains(&o) {
            buf.push(W { p: 200_000_000 + o as i32, s: 0, t: 1 }); // CJK class (fallback)
            continue;
        }
        buf.push(W { p: 1_000_000_000 + o as i32, s: 0, t: 1 }); // catch-all (fallback)
    }
}

/// `a.localeCompare(b)` sign: -1 / 0 / 1, per the module docs' model.
pub fn js_compare(a: &str, b: &str) -> i8 {
    if a == b {
        return 0;
    }
    let mut wa: Vec<W> = Vec::new();
    let mut wb: Vec<W> = Vec::new();
    weights(a, &mut wa);
    weights(b, &mut wb);
    for lvl in 0..3 {
        let n = wa.len().min(wb.len());
        for i in 0..n {
            let (x, y) = match lvl {
                0 => (wa[i].p, wb[i].p),
                1 => (wa[i].s, wb[i].s),
                _ => (wa[i].t, wb[i].t),
            };
            if x != y {
                return if x > y { 1 } else { -1 };
            }
        }
        if wa.len() != wb.len() {
            return if wa.len() > wb.len() { 1 } else { -1 };
        }
    }
    0
}
