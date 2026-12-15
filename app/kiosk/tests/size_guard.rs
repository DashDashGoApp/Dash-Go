// Source size guard — same rule as the Go server's refactor_domains_test.go: non-test, non-generated
// .rs files stay ≤ 400 lines. Split files; do not raise the limit. Generated tables carry a GENERATED header.
use std::path::Path;

const LIMIT: usize = 400;

fn walk(dir: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() { walk(&p, out); continue; }
        if p.extension().and_then(|x| x.to_str()) != Some("rs") { continue; }
        let src = std::fs::read_to_string(&p).unwrap();
        if src.lines().take(5).any(|l| l.contains("GENERATED")) { continue; }
        let n = src.lines().count();
        if n > LIMIT { out.push(format!("{} has {n} lines (limit {LIMIT})", p.display())); }
    }
}

#[test]
fn kiosk_sources_stay_navigable() {
    let mut bad = vec![];
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut bad);
    assert!(bad.is_empty(), "split these files:\n{}", bad.join("\n"));
}
