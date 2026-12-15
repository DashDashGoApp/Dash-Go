//! T6-C3: read-only reader for WebKitGTK's localStorage database (`ItemTable`).
//!
//! The frozen web kiosk keeps localStorage in a per-origin SQLite file
//! (`http_<host>_<port>.localstorage`) with the schema
//!
//! ```sql
//! CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE,
//!                         value BLOB NOT NULL ON CONFLICT FAIL)
//! ```
//!
//! Keys are SQLite TEXT in the database's declared text encoding; values are
//! UTF-16LE text with no BOM, stored as BLOB. The live profile has an
//! un-checkpointed WAL, so the newest committed state is *in the `-wal` file*:
//! we open the main file plus its sibling `-wal` (never `-shm`, never a lock,
//! never a write) and overlay the latest committed frame per page.
//!
//! Format references (sqlite.org/fileformat2.html unless noted):
//! * §1.2/1.3 database header, page size, reserved space, text encoding;
//! * §1.5 b-tree pages (types 5 = interior table, 13 = leaf table, cell
//!   pointer array, 4-byte right-most pointer);
//! * §2.6 cell payload overflow pages (X, M, K local-payload rule, 4-byte
//!   next-page pointer per overflow page);
//! * §2.1 varints and §2.7 record format / serial types (in `record`);
//! * §4 sqlite_schema is a table b-tree rooted at page 1.
//! * WAL (https://sqlite.org/fileformat2.html#walformat): 32-byte header,
//!   24-byte frame headers, cumulative checksums (magic 0x377f0682 =
//!   little-endian words, 0x377f0683 = big-endian), frames usable only up to
//!   the last commit frame (dbsize != 0) — implemented in `wal`.
//!
//! Only the shapes above are supported; anything else is a typed
//! [`LsdbError`], never a panic.
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

mod record;
mod wal;

use record::{be_u16, be_u32, decode_record, decode_utf16, varint, Col};

#[derive(Debug)]
pub enum LsdbError {
    Io(std::io::Error),
    /// Not a SQLite 3 database (bad magic or too short for a header).
    NotSqlite,
    /// Structurally short data at a named location.
    Truncated(&'static str),
    /// Valid SQLite, but a shape this ItemTable reader does not implement.
    Unsupported(&'static str),
    /// Internally inconsistent page/cell/record data.
    Corrupt(&'static str),
    /// A key or value that is not valid text in its declared encoding.
    BadText(&'static str),
}

impl fmt::Display for LsdbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "lsdb: io: {e}"),
            Self::NotSqlite => f.write_str("lsdb: not a SQLite 3 database"),
            Self::Truncated(what) => write!(f, "lsdb: truncated {what}"),
            Self::Unsupported(what) => write!(f, "lsdb: unsupported {what}"),
            Self::Corrupt(what) => write!(f, "lsdb: corrupt {what}"),
            Self::BadText(what) => write!(f, "lsdb: invalid {what} text"),
        }
    }
}

impl std::error::Error for LsdbError {}

impl From<std::io::Error> for LsdbError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

const MAGIC: &[u8; 16] = b"SQLite format 3\0";
pub(super) const MAX_PAGES: usize = 1 << 22;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Enc {
    Utf8,
    Utf16Le,
    Utf16Be,
}

pub(super) struct Db {
    data: Vec<u8>,
    page_size: usize,
    usable: usize,
    enc: Enc,
    npages: usize,
}

/// Read every `ItemTable` row from `db` (and its sibling `-wal`, if present).
///
/// Opens both files read-only; never creates, locks or modifies anything.
pub fn read_item_table(db: &Path) -> Result<BTreeMap<String, String>, LsdbError> {
    let data = fs::read(db)?;
    if data.len() < 100 || &data[..16] != MAGIC {
        return Err(LsdbError::NotSqlite);
    }
    let raw_ps = u16::from_be_bytes([data[16], data[17]]);
    let page_size = if raw_ps == 1 { 65536 } else { raw_ps as usize };
    if !(512..=65536).contains(&page_size) || !page_size.is_power_of_two() {
        return Err(LsdbError::Unsupported("page size"));
    }
    let reserved = data[20] as usize;
    if reserved >= page_size {
        return Err(LsdbError::Corrupt("reserved-space byte"));
    }
    let enc = match u32::from_be_bytes([data[52], data[53], data[54], data[55]]) {
        0 | 1 => Enc::Utf8,
        2 => Enc::Utf16Le,
        3 => Enc::Utf16Be,
        _ => return Err(LsdbError::Corrupt("text encoding")),
    };
    if data.len() % page_size != 0 {
        return Err(LsdbError::Truncated("database file (partial page)"));
    }
    let mut out = Db {
        npages: data.len() / page_size,
        data,
        page_size,
        usable: page_size - reserved,
        enc,
    };
    // SQLite appends "-wal" to the db path; a present WAL is authoritative.
    if let Ok(w) = fs::read(sibling(db, "-wal")) {
        wal::apply(&mut out.data, &mut out.npages, out.page_size, &w)?;
    }
    out.read_rows()
}

fn sibling(db: &Path, suffix: &str) -> PathBuf {
    let mut s = db.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

impl Db {
    fn page(&self, pgno: u32) -> Result<&[u8], LsdbError> {
        let n = pgno as usize;
        if n == 0 {
            return Err(LsdbError::Corrupt("page number 0"));
        }
        if n > self.npages {
            return Err(LsdbError::Truncated("page reference past end of file"));
        }
        Ok(&self.data[(n - 1) * self.page_size..n * self.page_size])
    }

    fn read_rows(&self) -> Result<BTreeMap<String, String>, LsdbError> {
        let root = self.find_item_table()?;
        let mut out = BTreeMap::new();
        self.walk_table(root, &mut |payload| {
            let cols = decode_record(payload)?;
            if cols.len() != 2 {
                return Err(LsdbError::Unsupported("ItemTable column count"));
            }
            let key = match &cols[0] {
                Col::Text(b) => record::decode_text(b, self.enc)?,
                _ => return Err(LsdbError::Unsupported("non-text ItemTable key")),
            };
            let value = match &cols[1] {
                Col::Blob(b) => decode_utf16(b, true)?,
                _ => return Err(LsdbError::Unsupported("non-BLOB ItemTable value")),
            };
            out.insert(key, value);
            Ok(())
        })?;
        Ok(out)
    }

    /// Page 1 is the `sqlite_schema` table b-tree; find ItemTable's root page.
    fn find_item_table(&self) -> Result<u32, LsdbError> {
        let mut root = None;
        self.walk_table(1, &mut |payload| {
            let cols = decode_record(payload)?;
            if cols.len() >= 5
                && let (Col::Text(t), Col::Text(name), Col::Int(rp)) =
                    (&cols[0], &cols[1], &cols[3])
                && t == b"table"
                && name == b"ItemTable"
            {
                root = Some(*rp as u32);
            }
            Ok(())
        })?;
        root.ok_or(LsdbError::Unsupported("missing ItemTable (not a localStorage DB)"))
    }

    fn walk_table(
        &self,
        root: u32,
        f: &mut impl FnMut(&[u8]) -> Result<(), LsdbError>,
    ) -> Result<(), LsdbError> {
        let mut stack = vec![root];
        let mut seen = 0usize;
        while let Some(pgno) = stack.pop() {
            seen += 1;
            if seen > MAX_PAGES {
                return Err(LsdbError::Corrupt("b-tree cycle or runaway page count"));
            }
            let page = self.page(pgno)?;
            let hdr = if pgno == 1 { 100 } else { 0 };
            let ptype = *page.get(hdr).ok_or(LsdbError::Truncated("btree header"))?;
            if ptype != 5 && ptype != 13 {
                return Err(LsdbError::Unsupported("non-table b-tree page"));
            }
            let ncell = be_u16(page, hdr + 3)? as usize;
            let ptr_base = hdr + if ptype == 5 { 12 } else { 8 };
            let array_end = ptr_base
                .checked_add(ncell * 2)
                .filter(|e| *e <= self.usable)
                .ok_or(LsdbError::Corrupt("cell pointer array"))?;
            for i in 0..ncell {
                let cell = be_u16(page, ptr_base + 2 * i)? as usize;
                if cell < array_end || cell >= self.usable {
                    return Err(LsdbError::Corrupt("cell offset"));
                }
                let mut at = cell;
                if ptype == 5 {
                    let child = be_u32(page, at)?;
                    varint(page, &mut at)?; // rowid key
                    stack.push(child);
                } else {
                    let plen = varint(page, &mut at)? as usize;
                    varint(page, &mut at)?; // rowid
                    let payload = self.cell_payload(page, at, plen)?;
                    f(&payload)?;
                }
            }
            if ptype == 5 {
                stack.push(be_u32(page, hdr + 8)?); // right-most pointer
            }
        }
        Ok(())
    }

    /// Local bytes + overflow chain (§2.6). `at` is the payload's offset in `page`.
    fn cell_payload(&self, page: &[u8], at: usize, plen: usize) -> Result<Vec<u8>, LsdbError> {
        let u = self.usable;
        let x = u.checked_sub(35).ok_or(LsdbError::Unsupported("tiny usable size"))?;
        let m = ((u - 12) * 32 / 255).saturating_sub(23);
        let local = if plen <= x {
            plen
        } else {
            let k = m + (plen - m) % (u - 4);
            if k <= x { k } else { m }
        };
        if at.checked_add(local).is_none_or(|e| e > u) {
            return Err(LsdbError::Corrupt("cell payload past page end"));
        }
        let mut out = Vec::with_capacity(plen.min(1 << 20));
        out.extend_from_slice(&page[at..at + local]);
        if plen > local {
            let mut next = be_u32(page, at + local)?;
            let mut guard = 0usize;
            while out.len() < plen {
                guard += 1;
                if guard > MAX_PAGES {
                    return Err(LsdbError::Corrupt("overflow chain cycle"));
                }
                let p = self.page(next)?;
                next = be_u32(p, 0)?;
                let take = (u - 4).min(plen - out.len());
                out.extend_from_slice(&p[4..4 + take]);
            }
        }
        if out.len() != plen {
            return Err(LsdbError::Corrupt("overflow chain length"));
        }
        Ok(out)
    }
}
