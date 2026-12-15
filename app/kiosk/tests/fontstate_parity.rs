//! C-23 text parity gates over the recorded fontconfig states (fixtures/fontstate/).
//! dev_device.txt   = the real WebKitGTK 2.52.6 device (read-only fc-match probe)
//! container.txt  = the pinned dg-webkit:2.52.6 capture container (same probe)
//! Regenerate BOTH with tools/capture/capture_fontstate.sh (refuses divergent states).
//! Fixture content is app/system font configuration only — no household data.
use std::collections::BTreeMap;
use std::path::PathBuf;
use dashgo_kiosk::render::fc_rules::fontconfig_hinting;

fn fix() -> PathBuf {
    let root = match std::env::var("DASHGO_KIOSK_ROOT") {
        Ok(r) => PathBuf::from(r),
        Err(_) => PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    };
    root.join("fixtures/fontstate")
}

type Fields = BTreeMap<String, String>;

/// parse a probe fixture into (query, fields) blocks + the enabled conf.d names
fn parse(name: &str) -> (Vec<(String, Fields)>, Vec<String>) {
    let path = fix().join(name);
    let txt = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} missing ({e}) — run tools/capture/capture_fontstate.sh", path.display()));
    let mut blocks: Vec<(String, Fields)> = Vec::new();
    let mut confd: Vec<String> = Vec::new();
    let mut cur: Option<(String, Fields)> = None;
    let mut in_conf = false;
    for line in txt.lines() {
        if let Some(q) = line.strip_prefix("### QUERY ") {
            if let Some(b) = cur.take() { blocks.push(b); }
            cur = Some((q.to_string(), Fields::new()));
            in_conf = false;
        } else if line.trim_start().starts_with("###") {
            if let Some(b) = cur.take() { blocks.push(b); }
            in_conf = line.trim_end() == "### CONF.D";
        } else if in_conf {
            if !line.is_empty() { confd.push(line.to_string()); }
        } else if let Some((_, f)) = cur.as_mut() {
            if let Some((k, v)) = line.trim_start().split_once(':') {
                f.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    if let Some(b) = cur { blocks.push(b); }
    (blocks, confd)
}

/// `"DejaVu Sans"(s)` -> `DejaVu Sans`
fn quoted(v: &str) -> String {
    v.split('"').nth(1).unwrap_or(v).to_string()
}
/// `7.4(f)(s)` -> 7.4
fn num(v: &str) -> f32 {
    v.split('(').next().unwrap().trim().parse().unwrap_or_else(|_| panic!("bad number {v:?}"))
}
/// `True(s)` / `False(w)` -> bool
fn truth(v: &str) -> bool {
    v.starts_with("True")
}

/// The seven fields the rasteriser's pixel output actually depends on (C-3 test requirement).
const DECIDING: [&str; 7] = ["antialias", "hintstyle", "hinting", "autohint", "rgba", "lcdfilter", "embeddedbitmap"];

#[test]
fn container_fontstate_matches_device_on_deciding_fields() {
    let (dev, dev_conf) = parse("dev_device.txt");
    let (ctr, ctr_conf) = parse("container.txt");
    assert_eq!(dev_conf, ctr_conf, "enabled conf.d drop-ins differ (order matters: fontconfig parses in ls order)");
    assert!(dev_conf.iter().any(|c| c == "10-hinting-slight.conf"), "device hintstyle baseline missing from fixture");
    assert_eq!(dev.len(), ctr.len(), "probe query sets differ");
    for (qd, fd) in &dev {
        let fc = ctr.iter().find(|(q, _)| q == qd).unwrap_or_else(|| panic!("container lacks {qd:?}")).1.clone();
        for k in DECIDING {
            if let Some(want) = fd.get(k) {
                assert_eq!(fc.get(k).unwrap_or_else(|| panic!("container {qd:?} lacks {k}")), want,
                    "field {k} of query {qd:?} differs between container and the dev device");
            }
        }
    }
}

#[test]
fn device_state_is_the_hintslight_grayscale_baseline() {
    // what "the same font state" MEANS for this kiosk, pinned on the device fixture:
    // hintslight bytecode hinting (hintstyle 1, autohint off, antialias on), grayscale AA
    // (rgba none=5 -> the lcdfilter value is inert), TrueType outlines, no variable axes.
    let (blocks, conf) = parse("dev_device.txt");
    let sans = &blocks.iter().find(|(q, _)| q == "sans").expect("sans block").1;
    assert_eq!(quoted(&sans["family"]), "DejaVu Sans");
    assert_eq!(sans["antialias"], "True(w)");
    assert_eq!(sans["hintstyle"], "1(i)(w)", "10-hinting-slight");
    assert_eq!(sans["hinting"], "True(s)");
    assert_eq!(sans["autohint"], "False(s)", "TrueType bytecode, not the autohinter");
    assert_eq!(sans["rgba"], "5(i)(w)", "subpixel = none -> grayscale AA");
    assert_eq!(quoted(&sans["fontformat"]), "TrueType");
    assert_eq!(sans["variable"], "False(s)");
    // the six confs C-2 ports must be enabled on the device for the rule to exist at all
    for f in ["sans", "serif", "sans-mono", "lgc-sans", "lgc-serif", "lgc-sans-mono"] {
        let name = format!("20-unhint-small-dejavu-{f}.conf");
        assert!(conf.contains(&name), "device does not enable {name}");
    }
}

/// C-2 rule table: every recorded pixelsize row (DejaVu Sans/Serif/Mono x N in 4..12,
/// bracketing the threshold) must equal our port's decision. The bracket rows double as
/// proof of the two exact semantics of the conf:
///   pixelsize=7.6 (size 7.296 pt, hinted) -> the test measures PIXELSIZE, not points;
///   pixelsize=7.5 (hinted)                 -> `compare="less"`, not lessEqual.
#[test]
fn unhint_small_dejavu_rule_table_matches_device() {
    let (blocks, _) = parse("dev_device.txt");
    let (mut n, mut false_rows, mut true_rows) = (0usize, 0usize, 0usize);
    for (q, f) in &blocks {
        if !q.contains(":pixelsize=") { continue; }
        let family = quoted(&f["family"]);
        let px = num(&f["pixelsize"]);
        let want = truth(&f["hinting"]);
        assert_eq!(fontconfig_hinting(true, &family, px), want, "row {q:?} ({family} @ {px}px): device says hinting={want}");
        n += 1;
        if want { true_rows += 1; } else { false_rows += 1; }
        // the fixture rows themselves must carry the discriminating values (fixture sanity)
        if q.ends_with(":pixelsize=7.6") {
            assert!(num(f.get("size").expect("size field on 7.6 row")) < 7.5, "7.6px row should sit under 7.5 pt");
            assert!(want, "device hinted at 7.6px: rule cannot be a point-size rule");
        }
        if q.ends_with(":pixelsize=7.5") { assert!(want, "device hinted AT 7.5px: comparison is strict less"); }
    }
    assert!(n >= 30 && false_rows >= 3 && true_rows >= 3, "sweep table thin: n={n} f={false_rows} t={true_rows}");
    // and the port's declared threshold agrees with what the rows prove
    assert!(!fontconfig_hinting(true, "DejaVu Sans", 7.4999));
    assert!(fontconfig_hinting(true, "DejaVu Sans", 7.5));
}
