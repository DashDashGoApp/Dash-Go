//! F22l — the GENERATED default-builtins table is the 1.5.26 catalog, verbatim.
//!
//! `renderCtrlBuiltins` paints `defaultBuiltins()` (`control-content-osk.js:102`), i.e.
//! `CONFIG.compliments` with a `text` and no `_bday`. That list is the static catalog in
//! `app/ui/js/config-default-messages.js` (248 entries), which the native model had no copy of.
//! `app/kiosk/tools/gen_default_builtins.mjs` emits `src/data/default_builtins.rs`; this test
//! re-parses the JS source and diffs EVERY entry (text, legacy keys, `when`, holiday metadata and
//! weight) with its SOURCE key order — the same order the default-toggle write bodies serialize.
use std::path::Path;

use dashgo_kiosk::data::default_builtins::{self, ENTRIES};

fn src() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/ui/js/config-default-messages.js");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// One `{ … }` entry as canonical JSON, preserving the object's own key order.
struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && (self.b[self.i] as char).is_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) {
        self.ws();
        assert_eq!(self.b[self.i], c, "expected {:?} at {}", c as char, self.i);
        self.i += 1;
    }
    fn string(&mut self) -> String {
        self.eat(b'"');
        let mut out = String::new();
        while self.b[self.i] != b'"' {
            if self.b[self.i] == b'\\' {
                let e = self.b[self.i + 1];
                out.push(match e {
                    b'n' => '\n',
                    b't' => '\t',
                    b'r' => '\r',
                    other => other as char,
                });
                self.i += 2;
            } else {
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i] != b'"' && self.b[self.i] != b'\\' {
                    self.i += 1;
                }
                out.push_str(std::str::from_utf8(&self.b[start..self.i]).expect("utf8"));
            }
        }
        self.i += 1;
        out
    }
    fn value(&mut self, out: &mut String) {
        self.ws();
        match self.b[self.i] {
            b'"' => out.push_str(&serde_json::to_string(&self.string()).expect("json string")),
            b'[' => {
                self.i += 1;
                out.push('[');
                self.ws();
                let mut first = true;
                while self.b[self.i] != b']' {
                    if !first {
                        out.push(',');
                    }
                    self.value(out);
                    first = false;
                    self.ws();
                    if self.b[self.i] == b',' {
                        self.i += 1;
                    }
                }
                self.i += 1;
                out.push(']');
            }
            _ => {
                let start = self.i;
                while self.i < self.b.len() && !b",}] \n\r\t".contains(&self.b[self.i]) {
                    self.i += 1;
                }
                out.push_str(std::str::from_utf8(&self.b[start..self.i]).expect("utf8"));
            }
        }
    }
    fn object(&mut self) -> String {
        self.eat(b'{');
        let mut out = String::from("{");
        let mut first = true;
        loop {
            self.ws();
            if self.b[self.i] == b'}' {
                self.i += 1;
                break;
            }
            if !first {
                out.push(',');
            }
            first = false;
            // JS object keys are bare identifiers (`text:`) or quoted.
            let k = if self.b[self.i] == b'"' {
                self.string()
            } else {
                let start = self.i;
                while self.i < self.b.len() && (self.b[self.i] as char).is_ascii_alphanumeric() {
                    self.i += 1;
                }
                String::from_utf8(self.b[start..self.i].to_vec()).expect("key")
            };
            out.push_str(&serde_json::to_string(&k).expect("json key"));
            self.eat(b':');
            out.push(':');
            self.value(&mut out);
            self.ws();
            if self.b[self.i] == b',' {
                self.i += 1;
            }
        }
        out.push('}');
        out
    }
}

/// Every object literal of `CONFIG.compliments.push( … )`, in source order.
fn js_entries() -> Vec<String> {
    let s = src();
    let start = s.find("CONFIG.compliments.push(").expect("the catalog push") + "CONFIG.compliments.push(".len();
    let end = s.rfind("\n);").expect("the catalog's closing paren");
    let mut p = P { b: s[start..end].as_bytes(), i: 0 };
    let mut out = Vec::new();
    loop {
        p.ws();
        // A `//` comment line may sit between entries.
        if p.i + 1 < p.b.len() && p.b[p.i] == b'/' && p.b[p.i + 1] == b'/' {
            while p.i < p.b.len() && p.b[p.i] != b'\n' {
                p.i += 1;
            }
            continue;
        }
        if p.i >= p.b.len() {
            break;
        }
        out.push(p.object());
        p.ws();
        if p.i < p.b.len() && p.b[p.i] == b',' {
            p.i += 1;
        }
    }
    out
}

#[test]
fn the_generated_table_is_the_js_catalog_verbatim() {
    let js = js_entries();
    assert_eq!(js.len(), 248, "the 1.5.26 catalog is 248 entries");
    assert_eq!(ENTRIES.len(), js.len(), "generated row count");
    for (i, want) in js.iter().enumerate() {
        assert_eq!(
            ENTRIES[i], want,
            "entry {i} differs from app/ui/js/config-default-messages.js (re-run \
             `node app/kiosk/tools/gen_default_builtins.mjs`)"
        );
    }
}

#[test]
fn every_entry_is_a_usable_builtin() {
    let v = default_builtins::values();
    assert_eq!(v.len(), 248);
    assert!(v.iter().all(|d| d.get("text").and_then(|t| t.as_str()).is_some_and(|t| !t.is_empty())));
    // The `.builtinrow` meta line has real inputs: some entries carry `when`, some holiday metadata.
    assert!(v.iter().any(|d| d.get("when").is_some()), "no `when` entry to render");
    assert!(v.iter().any(|d| d.get("holidayTone").and_then(|t| t.as_str()) == Some("direct")));
}
