//! A small, read-only SQLite reader — just enough to read whole tables.
//!
//! Phones keep their indexes in SQLite: an iPhone backup's file list
//! (Manifest.db), the Photos library (Photos.sqlite), Messages, WhatsApp.
//! A database file is a sequence of fixed-size pages; each table is a B-tree
//! of pages whose leaves hold rows, and a row too big for its page continues
//! on a chain of overflow pages. Format: <https://www.sqlite.org/fileformat.html>

use std::collections::{HashMap, HashSet};
use std::io;

mod deleted;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    pub fn as_int(&self) -> Option<i64> {
        match self { Value::Int(n) => Some(*n), _ => None }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self { Value::Text(s) => Some(s), _ => None }
    }

    pub fn as_blob(&self) -> Option<&[u8]> {
        match self { Value::Blob(b) => Some(b), _ => None }
    }
}

/// A table's rows, with its column names to look values up by.
pub struct Table {
    pub columns: Vec<String>,
    pub rows:    Vec<Vec<Value>>,
}

impl Table {
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.eq_ignore_ascii_case(name))
    }
}

pub struct Database {
    bytes:     Vec<u8>,
    page_size: usize,
    usable:    usize, // page size minus space reserved at the end of each page
    /// Newer versions of pages, from the write-ahead log.
    overlay:   HashMap<u32, Vec<u8>>,
    /// The whole log, kept because its older frames can hold deleted rows.
    wal:       Vec<u8>,
}

const MAX_DEPTH: usize = 64;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("damaged database: {what}"))
}

impl Database {
    pub fn open(bytes: Vec<u8>) -> io::Result<Self> {
        Self::open_with_wal(bytes, None)
    }

    /// Opens a database together with its write-ahead log (`name-wal`),
    /// if it has one. A live database keeps its newest changes there.
    pub fn open_with_wal(bytes: Vec<u8>, wal: Option<&[u8]>) -> io::Result<Self> {
        let mut db = Self::open_main(bytes)?;
        if let Some(wal) = wal {
            db.apply_wal(wal);
            db.wal = wal.to_vec();
        }
        Ok(db)
    }

    fn open_main(bytes: Vec<u8>) -> io::Result<Self> {
        if bytes.len() < 100 || !bytes.starts_with(b"SQLite format 3\0") {
            return Err(bad("not an SQLite file"));
        }
        let page_size = match u16::from_be_bytes([bytes[16], bytes[17]]) {
            1 => 65_536,
            n => n as usize,
        };
        if !page_size.is_power_of_two() || page_size < 512 {
            return Err(bad("page size"));
        }
        // SQLite requires at least 480 usable bytes per page; the payload
        // arithmetic below relies on it.
        let usable = page_size.saturating_sub(bytes[20] as usize);
        if usable < 480 {
            return Err(bad("reserved space"));
        }
        Ok(Self { bytes, page_size, usable, overlay: HashMap::new(), wal: Vec::new() })
    }

    /// The log is a header and a series of frames, each a page number plus
    /// that page's new contents. Frames count once a commit frame (one that
    /// records the new database size) closes their transaction. Salts and a
    /// running checksum tell current frames from leftovers of older logs.
    fn apply_wal(&mut self, wal: &[u8]) {
        let be = |b: &[u8]| u32::from_be_bytes(b[..4].try_into().unwrap());
        if wal.len() < 32 {
            return;
        }
        let big_endian = match be(&wal[0..]) {
            0x377F_0683 => true,
            0x377F_0682 => false,
            _ => return,
        };
        if be(&wal[8..]) as usize != self.page_size {
            return;
        }
        let salt = &wal[16..24];
        let (mut s0, mut s1) = wal_checksum(&wal[..24], big_endian, (0, 0));
        if (s0, s1) != (be(&wal[24..]), be(&wal[28..])) {
            return;
        }
        let mut pending = Vec::new();
        let mut pos = 32;
        while pos + 24 + self.page_size <= wal.len() {
            let (header, page) = (&wal[pos..pos + 24], &wal[pos + 24..pos + 24 + self.page_size]);
            if &header[8..16] != salt {
                break;
            }
            (s0, s1) = wal_checksum(page, big_endian, wal_checksum(&header[..8], big_endian, (s0, s1)));
            if (s0, s1) != (be(&header[16..]), be(&header[20..])) {
                break; // torn write: stop at the last good frame
            }
            pending.push((be(&header[0..]), page.to_vec()));
            if be(&header[4..]) != 0 {
                self.overlay.extend(pending.drain(..)); // a commit
            }
            pos += 24 + self.page_size;
        }
    }

    /// Every row of the named table. Older rows written before an
    /// `ALTER TABLE ... ADD COLUMN` are padded with `Null`.
    pub fn table(&self, name: &str) -> io::Result<Table> {
        let (root, sql) = self.schema(name)?;
        let columns = column_names(&sql);
        let rowid_column = rowid_alias(&sql);

        let mut rows = Vec::new();
        self.walk(root, 0, &mut HashSet::new(), &mut |rowid, mut row| {
            row.resize(columns.len().max(row.len()), Value::Null);
            // An INTEGER PRIMARY KEY column is stored as NULL; its value is the rowid.
            if let Some(i) = rowid_column
                && row.get(i) == Some(&Value::Null)
            {
                row[i] = Value::Int(rowid);
            }
            rows.push(row);
        })?;
        Ok(Table { columns, rows })
    }

    /// A table's root page and its CREATE TABLE statement. Page 1 holds the
    /// schema: rows of (type, name, tbl_name, rootpage, sql).
    fn schema(&self, name: &str) -> io::Result<(u32, String)> {
        let mut schema = Vec::new();
        self.walk(1, 0, &mut HashSet::new(), &mut |_, row| schema.push(row))?;
        let entry = schema
            .iter()
            .find(|r| r.first().and_then(Value::as_text) == Some("table") && r.get(1).and_then(Value::as_text).is_some_and(|n| n.eq_ignore_ascii_case(name)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no table {name}")))?;
        let root = entry.get(3).and_then(Value::as_int).ok_or_else(|| bad("root page"))? as u32;
        let sql = entry.get(4).and_then(Value::as_text).unwrap_or_default().to_string();
        Ok((root, sql))
    }

    fn page(&self, number: u32) -> io::Result<&[u8]> {
        if let Some(page) = self.overlay.get(&number) {
            return Ok(page);
        }
        let start = (number as usize).checked_sub(1).ok_or_else(|| bad("page 0"))? * self.page_size;
        self.bytes.get(start..start + self.page_size).ok_or_else(|| bad("page past end of file"))
    }

    /// Visits every row of the table B-tree rooted at `number`. Offsets
    /// inside a page come from the file and may be damaged, so every read is
    /// checked; `seen` stops a damaged tree that points back at itself.
    fn walk(&self, number: u32, depth: usize, seen: &mut HashSet<u32>, visit: &mut dyn FnMut(i64, Vec<Value>)) -> io::Result<()> {
        if depth > MAX_DEPTH {
            return Err(bad("tree too deep"));
        }
        if !seen.insert(number) {
            return Err(bad("loop in tree"));
        }
        let page = self.page(number)?;
        let past_end = || bad("cell past end of page");
        let header = if number == 1 { 100 } else { 0 }; // page 1 starts with the file header
        let kind = page[header];
        let cells = u16::from_be_bytes([page[header + 3], page[header + 4]]) as usize;
        let interior = kind == 0x05;
        if kind != 0x05 && kind != 0x0D {
            return Err(bad("not a table page"));
        }
        let pointers = header + if interior { 12 } else { 8 };

        for i in 0..cells {
            let at = pointers + 2 * i;
            let cell = page.get(at..at + 2).ok_or_else(past_end)?;
            let cell = u16::from_be_bytes([cell[0], cell[1]]) as usize;
            if interior {
                // Interior cell: child page, then a rowid key we don't need.
                let child = be32(page.get(cell..).ok_or_else(past_end)?).ok_or_else(past_end)?;
                self.walk(child, depth + 1, seen, visit)?;
            } else {
                let (payload_len, n1) = varint(page.get(cell..).ok_or_else(past_end)?);
                let (rowid, n2) = varint(page.get(cell + n1..).ok_or_else(past_end)?);
                let payload = self.payload(page, cell + n1 + n2, payload_len as usize)?;
                visit(rowid as i64, record(&payload)?);
            }
        }
        if interior {
            let right = be32(&page[header + 8..]).ok_or_else(past_end)?;
            self.walk(right, depth + 1, seen, visit)?;
        }
        Ok(())
    }

    /// A row's bytes: the part stored in the page, plus overflow pages.
    fn payload(&self, page: &[u8], at: usize, len: usize) -> io::Result<Vec<u8>> {
        let u = self.usable;
        // A row can't be bigger than the whole database: a damaged length
        // would otherwise follow overflow pages until memory runs out.
        if len > self.bytes.len() + self.overlay.len() * self.page_size {
            return Err(bad("row longer than the database"));
        }
        let max_local = u - 35;
        let local = if len <= max_local {
            len
        } else {
            let min_local = (u - 12) * 32 / 255 - 23;
            let k = min_local + (len - min_local) % (u - 4);
            if k <= max_local { k } else { min_local }
        };
        let mut out = page.get(at..at + local).ok_or_else(|| bad("cell past end of page"))?.to_vec();
        if local < len {
            let mut next = be32(&page[at + local..]).ok_or_else(|| bad("cell past end of page"))?;
            while out.len() < len {
                if next == 0 {
                    return Err(bad("overflow chain ends early"));
                }
                let overflow = self.page(next)?;
                next = u32::from_be_bytes(overflow[..4].try_into().unwrap());
                let take = (len - out.len()).min(u - 4);
                out.extend_from_slice(&overflow[4..4 + take]);
            }
        }
        Ok(out)
    }
}

/// A big-endian u32 from the first four bytes, if there are four.
fn be32(b: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?))
}

/// The WAL's running checksum over 8-byte steps.
fn wal_checksum(bytes: &[u8], big_endian: bool, (mut s0, mut s1): (u32, u32)) -> (u32, u32) {
    for step in bytes.as_chunks::<8>().0 {
        let word = |b: &[u8]| {
            let b: [u8; 4] = b.try_into().unwrap();
            if big_endian { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) }
        };
        s0 = s0.wrapping_add(word(&step[..4])).wrapping_add(s1);
        s1 = s1.wrapping_add(word(&step[4..])).wrapping_add(s0);
    }
    (s0, s1)
}

/// SQLite's variable-length integer: up to 9 bytes, 7 bits each (8 in the last).
fn varint(b: &[u8]) -> (u64, usize) {
    let mut v = 0u64;
    for (i, &byte) in b.iter().take(9).enumerate() {
        if i == 8 {
            return ((v << 8) | byte as u64, 9);
        }
        v = (v << 7) | (byte & 0x7F) as u64;
        if byte & 0x80 == 0 {
            return (v, i + 1);
        }
    }
    (v, b.len().min(9))
}

/// A row: a header of type codes, then the values they describe.
fn record(payload: &[u8]) -> io::Result<Vec<Value>> {
    let (header_len, mut pos) = varint(payload);
    let header_len = header_len as usize;
    let mut body = header_len;
    let mut values = Vec::new();
    while pos < header_len {
        let (kind, n) = varint(payload.get(pos..).ok_or_else(|| bad("row header past end of row"))?);
        pos += n;
        let size = value_size(kind).ok_or_else(|| bad("reserved type code"))?;
        let end = body.checked_add(size).ok_or_else(|| bad("value past end of row"))?;
        let bytes = payload.get(body..end).ok_or_else(|| bad("value past end of row"))?;
        body += size;
        values.push(decode(kind, bytes));
    }
    Ok(values)
}

/// How many body bytes a value of this serial type takes; `None` for the
/// reserved types 10 and 11.
fn value_size(kind: u64) -> Option<usize> {
    Some(match kind {
        0 | 8 | 9 => 0,
        1 => 1, 2 => 2, 3 => 3, 4 => 4, 5 => 6, 6 | 7 => 8,
        k if k >= 12 => usize::try_from((k - 12) / 2).ok()?,
        _ => return None,
    })
}

/// A value from its serial type and exactly `value_size(kind)` bytes.
fn decode(kind: u64, bytes: &[u8]) -> Value {
    let int = || {
        let shift = 64 - 8 * bytes.len() as u32;
        ((bytes.iter().fold(0u64, |v, &b| (v << 8) | b as u64) << shift) as i64) >> shift // sign-extend
    };
    match kind {
        0 => Value::Null,
        1..=6 => Value::Int(int()),
        7 => Value::Real(f64::from_be_bytes(bytes.try_into().unwrap_or_default())),
        8 => Value::Int(0),
        9 => Value::Int(1),
        k if k % 2 == 0 => Value::Blob(bytes.to_vec()),
        _ => Value::Text(String::from_utf8_lossy(bytes).into_owned()),
    }
}

/// Column names from a CREATE TABLE statement.
fn column_names(sql: &str) -> Vec<String> {
    let (Some(open), Some(close)) = (sql.find('('), sql.rfind(')')) else { return Vec::new() };
    if close < open {
        return Vec::new();
    }
    let mut columns = Vec::new();
    let (mut depth, mut start) = (0, open + 1);
    let body = &sql[..close];
    for (i, c) in body.char_indices().skip_while(|&(i, _)| i <= open) {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                columns.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    columns.push(&body[start..]);
    const CONSTRAINTS: [&str; 5] = ["PRIMARY", "UNIQUE", "CHECK", "FOREIGN", "CONSTRAINT"];
    columns
        .iter()
        .filter_map(|def| def.split(|c: char| c.is_whitespace() || c == '(').find(|t| !t.is_empty()))
        .map(|name| name.trim_matches(['"', '`', '[', ']', '\'']).to_string())
        .filter(|name| !CONSTRAINTS.iter().any(|k| name.eq_ignore_ascii_case(k)))
        .collect()
}

/// Which column, if any, is an alias for the rowid (`x INTEGER PRIMARY KEY`).
fn rowid_alias(sql: &str) -> Option<usize> {
    let names = column_names(sql);
    let upper = sql.to_uppercase();
    names.iter().position(|name| {
        let pattern = format!("{} INTEGER PRIMARY KEY", name.to_uppercase());
        upper.contains(&pattern)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Database {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/sqlite-test.db")).unwrap();
        Database::open(bytes).unwrap()
    }

    #[test]
    fn reads_every_row_of_a_multi_level_table() {
        let table = test_db().table("items").unwrap();
        assert_eq!(table.columns, ["id", "name", "size", "ratio", "data", "note"]);
        assert_eq!(table.rows.len(), 2000);
        let (id, name, size, ratio) = (0, table.column("name").unwrap(), 2, 3);
        let row = &table.rows[41]; // rows come back in rowid order
        assert_eq!(row[id], Value::Int(42));
        assert_eq!(row[name], Value::Text("item 42".into()));
        assert_eq!(row[size], Value::Int(41_500));
        assert_eq!(row[ratio], Value::Real(10.5));
    }

    #[test]
    fn values_of_every_kind() {
        let table = test_db().table("items").unwrap();
        let row = &table.rows[6];
        assert_eq!(row[1], Value::Text("naïve ✓".into()));
        assert_eq!(row[2], Value::Null);
        assert_eq!(row[3], Value::Real(-1.5));
        assert_eq!(row[5], Value::Null, "added after this row was written");
        assert_eq!(table.rows[1999][5], Value::Text("later".into()));
    }

    #[test]
    fn follows_overflow_pages() {
        let table = test_db().table("items").unwrap();
        let expected: Vec<u8> = (0..20).flat_map(|_| 0..=255u8).collect();
        assert_eq!(table.rows[999][4], Value::Blob(expected));
    }

    #[test]
    fn varints_and_schema_parsing() {
        assert_eq!(varint(&[0x7F]), (127, 1));
        assert_eq!(varint(&[0x81, 0x00]), (128, 2));
        assert_eq!(varint(&[0xFF; 9]), (u64::MAX, 9));
        let sql = "CREATE TABLE Files (fileID TEXT PRIMARY KEY, domain TEXT, flags INTEGER, file BLOB, UNIQUE(fileID))";
        assert_eq!(column_names(sql), ["fileID", "domain", "flags", "file"]);
        assert_eq!(rowid_alias("CREATE TABLE t (z_pk INTEGER PRIMARY KEY, a)"), Some(0));
        assert_eq!(rowid_alias(sql), None);
    }

    #[test]
    fn reads_changes_still_in_the_write_ahead_log() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata");
        let main = std::fs::read(format!("{dir}/sqlite-wal.db")).unwrap();
        let wal = std::fs::read(format!("{dir}/sqlite-wal.db-wal")).unwrap();
        let state = |t: &Table| t.rows.iter().map(|r| r[1].as_int().unwrap()).collect::<Vec<_>>();

        let without = Database::open(main.clone()).unwrap().table("ZASSET").unwrap();
        assert_eq!(state(&without), [0, 0]);

        let with = Database::open_with_wal(main.clone(), Some(&wal)).unwrap().table("ZASSET").unwrap();
        assert_eq!(state(&with), [0, 1, 0], "row 2 trashed and row 3 added in the log");

        // A log whose last frame was torn keeps only what was committed before it.
        let mut torn = wal.clone();
        let last = torn.len() - 1;
        torn[last] ^= 0xFF;
        // Both changes were one transaction, so a torn commit frame drops both.
        let partial = Database::open_with_wal(main, Some(&torn)).unwrap().table("ZASSET").unwrap();
        assert_eq!(state(&partial), [0, 0]);
    }

    #[test]
    fn rejects_other_files() {
        assert!(Database::open(b"not a database".repeat(10)).is_err());
        assert!(test_db().table("missing").is_err());
    }

    /// Damaged databases (common in old backups) must give errors, never a crash.
    #[test]
    fn damaged_databases_never_panic() {
        let dir = env!("CARGO_MANIFEST_DIR");
        let read = |name: &str| std::fs::read(format!("{dir}/testdata/{name}")).unwrap();
        let (plain, main, wal) = (read("sqlite-test.db"), read("sqlite-wal.db"), read("sqlite-wal.db-wal"));
        let mut rng = crate::fuzz::Rng::new(0x1234_5678_9ABC_DEF1);
        for round in 0..crate::fuzz::rounds(300) {
            let (mut db, mut log) = (if round % 3 == 0 { plain.clone() } else { main.clone() }, wal.clone());
            match round % 3 {
                2 => rng.damage(&mut log, 8192),
                _ => rng.damage(&mut db, 8192),
            }
            let log = (round % 3 != 0).then_some(&log[..]);
            if let Ok(db) = Database::open_with_wal(db, log) {
                let _ = db.table("items");
                let _ = db.table("ZASSET");
            }
        }
    }

    /// An interior page that points back at itself must not loop forever.
    #[test]
    fn a_tree_that_loops_is_an_error() {
        let mut bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/sqlite-test.db")).unwrap();
        let db = Database::open(bytes.clone()).unwrap();
        let mut schema = Vec::new();
        db.walk(1, 0, &mut HashSet::new(), &mut |_, row| schema.push(row)).unwrap();
        let root = schema.iter().find(|r| r[1].as_text() == Some("items")).unwrap()[3].as_int().unwrap() as usize;
        let page = (root - 1) * db.page_size;
        assert_eq!(bytes[page], 0x05, "items needs an interior root page");
        bytes[page + 8..page + 12].copy_from_slice(&(root as u32).to_be_bytes()); // right child: itself
        let err = Database::open(bytes).unwrap().table("items").err().unwrap();
        assert!(err.to_string().contains("loop"), "{err}");
    }
}
