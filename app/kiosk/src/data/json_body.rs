//! One JSON object with the keys in the order given — the JS literal's own order.
//!
//! `serde_json`'s default `Map` is a `BTreeMap`, so a body built with `json!` would post its keys
//! alphabetically. Nothing on the server cares, but every body in this crate is compared
//! byte-for-byte against the 1.5.26 wire bytes in its gate, so the order the browser used is the
//! order the port has to produce. Escaping stays serde's: only the ORDER is hand-made.
use serde_json::Value;

pub fn obj(pairs: &[(&str, Value)]) -> String {
    let mut s = String::from("{");
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&Value::String((*k).to_string()).to_string());
        s.push(':');
        s.push_str(&v.to_string());
    }
    s.push('}');
    s
}
