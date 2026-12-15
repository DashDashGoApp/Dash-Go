// Byte-identical Rust port of the SYNTHETIC title generator inside
// app/kiosk/tools/capture/cal_wrap_page.html (mulberry32 + the neutral word lists). The gate
// re-wraps titles per case id WITHOUT any text in the fixtures, so this port must match the
// page exactly; the gate asserts the regenerated length equals the captured `len` for every
// one of the 320 chips, so drift fails loudly. Strings are pure BMP single-code-unit chars,
// so JS `.length` == Rust `chars().count()`. NEVER put real calendar text in here.

fn mulberry32(state: &mut u32) -> f64 {
    *state = state.wrapping_add(0x6d2b79f5);
    let a = *state;
    let mut t = (a ^ (a >> 15)).wrapping_mul(a | 1);
    t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61))) ^ t;
    ((t ^ (t >> 14)) as f64) / 4294967296.0
}

const GROUPS: [&[&str]; 7] = [
    &[
        "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "kilo", "lima", "mike", "november", "oscar",
        "papa", "quebec", "romeo", "sierra", "tango", "uniform", "victor", "whiskey", "xray", "yankee", "zulu", "harbor", "meadow",
        "summit", "valley", "ridge", "canyon", "beacon", "lattice", "anchor", "signal", "relay", "depot", "pier", "grove", "basin",
    ],
    &["Event", "A12", "B7", "C103", "D42", "E9", "F2031", "Item", "Slot"],
    &[
        "well-known", "pre-test", "alpha-bravo", "run-time", "follow-up", "up-front", "12-ounce", "10-fold", "4-gate", "A-7-b", "x-9",
    ],
    &["Supercalifragilisticword", "antidisestablishmentarianism", "electroencephalography"],
    &["1024", "2026", "8675309", "3.14159", "42", "7"],
    &["note.", "item,", "step:", "done!", "list;", "(open)", "[grid]", "{ref}", "?..."],
    &["caf\u{e9}", "ni\u{f1}o", "se\u{f1}or", "cr\u{e8}me", "na\u{ef}ve", "r\u{e9}sum\u{e9}"],
];

/// `title(i)` from the capture page: lengths 1..120 across the 160 chips; slice-cut may end
/// mid-word (break-word stress); trailing spaces trimmed; never empty.
pub fn title(i: usize) -> String {
    // JS seed: `0xc5d20000 + i * 2654435761` then ToInt32 -> u32 bit pattern.
    let mut state = 0xc5d20000u32.wrapping_add((i as u32).wrapping_mul(2654435761));
    let l = 1 + (((i * 119) as f64) / 159.0 + 0.5).floor() as usize;
    let mut out = String::new();
    while out.chars().count() < l {
        let g = GROUPS[(mulberry32(&mut state) * GROUPS.len() as f64) as usize];
        out.push_str(g[(mulberry32(&mut state) * g.len() as f64) as usize]);
        out.push(' ');
    }
    out = out.chars().take(l).collect();
    let trimmed = out.trim_end_matches(' ');
    if trimmed.is_empty() {
        "a".to_string()
    } else {
        trimmed.to_string()
    }
}

#[test]
fn generator_matches_node_goldens() {
    // golden values recorded from the page's own JS in node (C5d2 session):
    let mut s = 0xc5d20000u32;
    let f = [mulberry32(&mut s), mulberry32(&mut s), mulberry32(&mut s)];
    assert_eq!((f[0] * 1e9) as u64, 440263251);
    assert_eq!((f[1] * 1e9) as u64, 983646144);
    assert_eq!((f[2] * 1e9) as u64, 829683524);
    assert_eq!(title(0), "e");
    assert_eq!(title(1), "42");
    assert_eq!(title(14), "step: lima");
    assert_eq!(title(27), "alpha-bravo 1024 7 up"); // digit-hyphen corpus token landed here
    assert_eq!(title(79).chars().count(), 59);
    assert_eq!(
        title(159),
        "E9 (open) Item romeo ni\u{f1}o zulu well-known depot 3.14159 kilo Item Supercalifragilisticword A12 item, lattice quebec done"
    );
    assert_eq!(title(0).chars().count(), 1);
    assert_eq!(title(159).chars().count(), 120);
    assert!(title(79).chars().count() <= 61);
}
