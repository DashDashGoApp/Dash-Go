//! FX42-3 — the rotation pool's time-independent TAIL, parsed once per payload revision.
//!
//! `assemble_comp_list` builds the list the picker draws from: active temporaries, active
//! scheduled entries, then the tail — customs, the surviving compiled-in defaults, feed items and
//! birthday entries (`messages-schedule.js:118-158`). The two head sources depend on the CLOCK
//! (a temporary expires at an exact millisecond, a `once` schedule opens and closes at an exact
//! millisecond), so they must be rebuilt per rotation; the tail depends only on the two payload
//! documents (`config/compliments.json`, `config/message-cache.json`) plus the compiled-in
//! catalog, and rebuilding it per rotation was ~250 `Value` deep clones plus a `MessageItem`
//! parse each — every 18-45 s, on the frame thread.
//!
//! # Why a content fingerprint, not a revision counter
//! The kiosk's `DashboardData` carries no payload revision: `load_dashboard` replaces whole
//! documents and a refresh can land any of them independently (`data/load.rs`). A stale cache
//! would be a wrong pool — a message that no longer exists, or a missing one — so the key is the
//! FULL CONTENT of both documents (every key, every string, in document order) plus the catalog.
//! The fingerprint is therefore an exact function of everything the tail reads, and a changed
//! payload can never hit: `tests/message_pool_cache.rs` mutates each input in turn and asserts the
//! cache rebuilds.
use serde_json::Value;

use super::item::MessageItem;
use super::pool::{rest_values, PoolPayloads};

/// 64-bit FNV-1a: a fast, allocation-free structural walk. Speed matters (this runs once per
/// rotation); collision resistance only has to hold within one kiosk's handful of documents, and a
/// collision would need a 64-bit hash of the whole document to collide — the same assumption the
/// render layer's item hashes already make (`render/scene.rs`).
pub fn value_hash(v: &Value) -> u64 {
    let mut h = Fnv::new();
    h.value(v);
    h.0
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, b: &[u8]) {
        for x in b {
            self.0 ^= *x as u64;
            self.0 = self.0.wrapping_mul(0x100_0000_01b3);
        }
    }
    fn tag(&mut self, t: u8) {
        self.bytes(&[t]);
    }
    fn value(&mut self, v: &Value) {
        match v {
            Value::Null => self.tag(0),
            Value::Bool(b) => {
                self.tag(1);
                self.tag(*b as u8);
            }
            Value::Number(n) => {
                self.tag(2);
                // the decimal text: `1` and `1.0` are the same JSON number for the tail's readers
                // (`to_number`/`as_f64`) only when their f64 values agree, so key on the f64 bits.
                self.bytes(&n.as_f64().unwrap_or(f64::NAN).to_bits().to_le_bytes());
            }
            Value::String(s) => {
                self.tag(3);
                self.bytes(s.as_bytes());
                self.bytes(&[0xff]); // separator: a string edge can never alias the next field
            }
            Value::Array(a) => {
                self.tag(4);
                self.bytes(&a.len().to_le_bytes());
                for x in a {
                    self.value(x);
                }
            }
            Value::Object(m) => {
                self.tag(5);
                self.bytes(&m.len().to_le_bytes());
                for (k, x) in m {
                    self.bytes(k.as_bytes());
                    self.bytes(&[0xfe]);
                    self.value(x);
                }
            }
        }
    }
}

/// The tail cache: the parsed tail plus the fingerprint it was built from.
pub struct PoolCache {
    key: Option<u64>,
    tail: Vec<MessageItem>,
    builds: u64,
}

impl PoolCache {
    pub fn new() -> PoolCache {
        PoolCache { key: None, tail: Vec::new(), builds: 0 }
    }

    /// The fingerprint of everything the tail reads.
    pub fn key_of(p: &PoolPayloads, builtin: &Value) -> u64 {
        let a = value_hash(p.compliments);
        let b = value_hash(p.message_cache);
        let c = value_hash(builtin);
        // mix (splitmix-style finalizer) so three independent documents cannot cancel per-field
        let x = a.rotate_left(17) ^ b.rotate_left(41) ^ c.rotate_left(7);
        let mut z = x ^ 0x9E37_79B9_7F4A_7C15;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// The parsed tail for these payloads, in JS order. Rebuilt only when the fingerprint moves.
    pub fn tail<'a>(&'a mut self, p: &PoolPayloads, builtin: &Value) -> &'a [MessageItem] {
        let k = Self::key_of(p, builtin);
        if self.key != Some(k) {
            self.key = Some(k);
            self.tail = rest_values(p, builtin).iter().map(MessageItem::from_value).collect();
            self.builds += 1;
        }
        &self.tail
    }

    /// How many times the tail was actually rebuilt (the cache's own evidence; 1 = never stale).
    pub fn builds(&self) -> u64 {
        self.builds
    }

    /// The fingerprint currently cached (`None` = nothing built yet).
    pub fn key(&self) -> Option<u64> {
        self.key
    }
}

impl Default for PoolCache {
    fn default() -> Self {
        PoolCache::new()
    }
}
