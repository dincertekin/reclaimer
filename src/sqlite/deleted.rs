//! Rows deleted from a table, read from the space SQLite left behind.
//!
//! Deleting a row doesn't erase it (unless the database uses
//! `secure_delete`). Its bytes stay in one of three places until reused:
//!
//! - **Free pages.** A page that no longer holds rows goes on the freelist
//!   unchanged, so its rows are still intact.
//! - **Free blocks.** Inside a page that is still in use, a deleted row's
//!   space becomes a free block. SQLite writes the block's own 4-byte header
//!   over the row's start, which held its length and rowid, so the row has to
//!   be found from the record that follows.
//! - **Old page versions.** In WAL mode, changes go to the log first. The
//!   main file's copy of a page and older frames in the log keep the rows
//!   as they were before.
//!
//! A table's shape (its column count, and a NULL in its INTEGER PRIMARY KEY
//! column) tells its rows from other tables' rows. Rows still in the table
//! are left out, by rowid when known and by content otherwise. An older
//! version of a row that was edited rather than deleted can't always be
//! told apart, so it may be reported as well.

use std::collections::HashSet;
use std::io;

use super::record::{be32, decode, value_size, varint};
use super::schema::{column_names, rowid_alias};
use super::{Database, Value};

/// A row as read from a page: its rowid, when that survived, and its values.
type RawRow = (Option<i64>, Vec<Value>);

/// A row found in free space. Its INTEGER PRIMARY KEY column holds the rowid
/// when it survived.
#[derive(Clone, Debug, PartialEq)]
pub struct DeletedRow {
    pub rowid: Option<i64>,
    pub values: Vec<Value>,
}

/// Table leaf pages hold rows. Interior pages hold none, but one that
/// started as a leaf and was split can still hold old rows in its free space.
const TABLE_LEAF: u8 = 0x0D;
const TABLE_INTERIOR: u8 = 0x05;

/// What a row of the table looks like.
struct Shape {
    columns: usize,
    alias: Option<usize>,
}

/// Text that wasn't valid UTF-8, so `decode` put replacement marks in it.
fn is_damaged_text(value: &Value) -> bool {
    matches!(value, Value::Text(text) if text.contains('\u{FFFD}'))
}

impl Shape {
    /// Rows written before an `ALTER TABLE ... ADD COLUMN` have fewer
    /// columns, but never fewer than half: that's another table.
    fn fits(&self, values: &[Value], carved: bool) -> bool {
        let (n, len) = (self.columns, values.len());
        len <= n
            && len * 2 > n
            && self.alias.is_none_or(|i| values.get(i).is_none_or(|v| *v == Value::Null))
            && values.iter().any(|v| *v != Value::Null)
            // A carved row's start was guessed: damaged text means a wrong guess.
            && !(carved && values.iter().any(is_damaged_text))
    }

    /// The row with every column present and the rowid in its alias column.
    fn complete(&self, rowid: Option<i64>, mut values: Vec<Value>) -> DeletedRow {
        values.resize(self.columns, Value::Null);
        if let (Some(i), Some(id)) = (self.alias, rowid) {
            values[i] = Value::Int(id);
        }
        DeletedRow { rowid, values }
    }
}

impl Database {
    /// Rows deleted from `table` that can still be read, oldest page first.
    pub fn deleted_rows(&self, table: &str) -> io::Result<Vec<DeletedRow>> {
        let (root, sql) = self.schema(table)?;
        let shape = Shape {
            columns: column_names(&sql).len(),
            alias: rowid_alias(&sql),
        };
        if shape.columns == 0 {
            return Ok(Vec::new());
        }

        // What's still in the table, to leave out.
        let mut live_ids = HashSet::new();
        let mut live_rows = HashSet::new();
        self.walk(root, 0, &mut HashSet::new(), &mut |rowid, values| {
            live_ids.insert(rowid);
            live_rows.insert(key(&shape.complete(None, values).values));
        })?;

        let mut intact = Vec::new();
        let mut carved = Vec::new();
        for (number, page) in self.page_versions() {
            let header = if number == 1 { 100 } else { 0 };
            match page.get(header) {
                Some(&TABLE_LEAF) => {
                    self.intact_cells(page, header, &shape, &mut intact);
                    carve_free_blocks(page, header, &shape, &mut carved);
                    carve_gap(page, header, 8, &shape, &mut carved);
                }
                Some(&TABLE_INTERIOR) => carve_gap(page, header, 12, &shape, &mut carved),
                _ => {}
            }
        }

        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        for (rowid, values) in intact.into_iter().chain(carved) {
            if rowid.is_some_and(|id| live_ids.contains(&id)) {
                continue;
            }
            let content = key(&shape.complete(None, values.clone()).values);
            if live_rows.contains(&content) || !seen.insert(content) {
                continue;
            }
            rows.push(shape.complete(rowid, values));
        }
        Ok(rows)
    }

    /// Every copy of every page: the main file's, then each frame in the log,
    /// including frames already replaced or left over from older logs.
    fn page_versions(&self) -> impl Iterator<Item = (u32, &[u8])> {
        let size = self.page_size;
        let main = self
            .bytes
            .chunks_exact(size)
            .zip(1u32..)
            .map(|(page, n)| (n, page));
        let frames = self
            .wal
            .get(32..)
            .unwrap_or_default()
            .chunks_exact(24 + size)
            .filter_map(|frame| Some((be32(frame)?, &frame[24..])));
        main.chain(frames)
    }

    /// Rows still referenced by a page's cell pointers. On a page that is
    /// in use these are live rows; on a free page or an old copy, they may
    /// have been deleted since.
    fn intact_cells(&self, page: &[u8], header: usize, shape: &Shape, out: &mut Vec<RawRow>) {
        let Some(cells) = be16(page, header + 3) else {
            return;
        };
        for i in 0..cells as usize {
            let Some(cell) = be16(page, header + 8 + 2 * i) else {
                return;
            };
            let cell = cell as usize;
            let Some(rest) = page.get(cell..) else {
                continue;
            };
            let (len, n1) = varint(rest);
            let Some(rest) = rest.get(n1..) else { continue };
            let (rowid, n2) = varint(rest);
            // A row that spilled onto overflow pages may have lost them; skip it.
            let Ok(payload) = self.payload(page, cell + n1 + n2, len as usize) else {
                continue;
            };
            if let Some(values) = record(&payload, 0, payload.len(), None)
                && shape.fits(&values, false)
            {
                out.push((Some(rowid as i64), values));
            }
        }
    }
}

/// Rows in a leaf page's free blocks: a chain, in ascending order, of
/// (next, size) headers each followed by free space.
fn carve_free_blocks(page: &[u8], header: usize, shape: &Shape, out: &mut Vec<RawRow>) {
    let mut block = be16(page, header + 1).unwrap_or(0) as usize;
    let mut steps = 0;
    while block != 0 && steps < 1000 {
        let (Some(next), Some(size)) = (be16(page, block), be16(page, block + 2)) else {
            break;
        };
        let end = (block + size as usize).min(page.len());
        carve_free_block(page, block, end, shape, out);
        if (next as usize) <= block {
            break;
        }
        block = next as usize;
        steps += 1;
    }
}

/// Rows in the unused gap between a page's cell pointers and its cells:
/// rows a page held before it was split, with their headers intact, and
/// free blocks the gap has since swallowed, with their (next, size) headers.
fn carve_gap(page: &[u8], header: usize, header_size: usize, shape: &Shape, out: &mut Vec<RawRow>) {
    let (Some(cells), Some(content)) = (be16(page, header + 3), be16(page, header + 5)) else {
        return;
    };
    let start = header + header_size + 2 * cells as usize;
    let end = if content == 0 {
        65_536
    } else {
        content as usize
    }
    .min(page.len());
    let mut at = start;
    while at < end {
        if let Some((rowid, values, next)) = whole_cell(page, at, end, shape) {
            out.push((Some(rowid), values));
            at = next;
            continue;
        }
        // A free block's size must match the cells parsed inside it exactly.
        let block_end = be16(page, at + 2)
            .map(|size| at + size as usize)
            .filter(|&e| e > at + 4 && e <= end);
        if let Some(block_end) = block_end {
            let mut found = Vec::new();
            let used = carve_free_block(page, at, block_end, shape, &mut found);
            if used == block_end {
                out.append(&mut found);
                at = block_end;
                continue;
            }
        }
        at += 1;
    }
}

/// Deleted cells in a free block, back to back when neighbours were merged.
/// A cell was: payload length, rowid, record header length, serial types,
/// values; the block's 4-byte header overwrote its start.
/// Returns where the last cell found ends.
fn carve_free_block(
    page: &[u8],
    start: usize,
    end: usize,
    shape: &Shape,
    out: &mut Vec<RawRow>,
) -> usize {
    let mut cell = start;
    while cell + 4 < end {
        let Some((values, body_end)) = clobbered_cell(page, cell, end, shape) else {
            break;
        };
        out.push((None, values));
        cell = body_end;
    }
    cell
}

/// A cell whose first 4 bytes are gone. Depending on how long its payload
/// length and rowid were, what survives starts with the header length, or
/// with the serial types, or (for 1-byte lengths) one type later still.
fn clobbered_cell(
    page: &[u8],
    cell: usize,
    end: usize,
    shape: &Shape,
) -> Option<(Vec<Value>, usize)> {
    let types = cell + 4;
    let header_at = |at: usize| {
        let (header_len, n) = varint(page.get(at..end)?);
        let header_end = at.checked_add(usize::try_from(header_len).ok()?)?;
        if header_len < 2 || at + n >= header_end {
            return None;
        }
        record_parts(page, at + n, Some(header_end), None, end)
    };
    let types_only = || record_parts(page, types, None, Some(shape.columns), end);
    // The first type of a table whose first column is its INTEGER PRIMARY
    // KEY is always NULL (0): it may be the one lost.
    let lost_first = || {
        if shape.alias != Some(0) {
            return None;
        }
        let (mut values, body_end) = record_parts(page, types, None, Some(shape.columns - 1), end)?;
        values.insert(0, Value::Null);
        Some((values, body_end))
    };
    let candidates = [header_at(types), types_only(), lost_first()]
        .into_iter()
        .chain((types + 1..=cell + 12).map(header_at));
    candidates
        .flatten()
        .find(|(values, _)| shape.fits(values, true))
}

/// A complete cell at `at` whose payload length matches its record exactly.
fn whole_cell(
    page: &[u8],
    at: usize,
    end: usize,
    shape: &Shape,
) -> Option<(i64, Vec<Value>, usize)> {
    let (len, n1) = varint(page.get(at..end)?);
    let (rowid, n2) = varint(page.get(at + n1..end)?);
    let start = at + n1 + n2;
    let payload_end = start.checked_add(usize::try_from(len).ok()?)?;
    if len < 2 || payload_end > end {
        return None;
    }
    let values = record(page, start, payload_end, None)?;
    shape
        .fits(&values, true)
        .then_some((rowid as i64, values, payload_end))
}

/// A record in `b[start..end]` that fills it exactly.
fn record(b: &[u8], start: usize, end: usize, columns: Option<usize>) -> Option<Vec<Value>> {
    let (header_len, n) = varint(b.get(start..end)?);
    let header_end = start.checked_add(usize::try_from(header_len).ok()?)?;
    let (values, body_end) = record_parts(b, start + n, Some(header_end), columns, end)?;
    (body_end == end).then_some(values)
}

/// Serial types from `types`, ending exactly at `header_end` or after
/// `columns` of them, then the values that follow. Returns the values and
/// where they end, which must be within `end`.
fn record_parts(
    b: &[u8],
    mut pos: usize,
    header_end: Option<usize>,
    columns: Option<usize>,
    end: usize,
) -> Option<(Vec<Value>, usize)> {
    let mut kinds = Vec::new();
    loop {
        match (header_end, columns) {
            (Some(h), _) if pos >= h => break,
            (None, Some(c)) if kinds.len() == c => break,
            (None, None) => return None,
            _ => {}
        }
        if kinds.len() > 4096 {
            return None;
        }
        let (kind, n) = varint(b.get(pos..end)?);
        if n == 0 {
            return None;
        }
        kinds.push(kind);
        pos += n;
    }
    if header_end.is_some_and(|h| pos != h) {
        return None;
    }
    let mut values = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let next = pos.checked_add(value_size(kind)?)?;
        if next > end {
            return None;
        }
        values.push(decode(kind, &b[pos..next]));
        pos = next;
    }
    Some((values, pos))
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// A row's content as a hashable key. `Value` holds floats, so it can't be
/// hashed directly; its debug text is exact for every value.
fn key(values: &[Value]) -> String {
    format!("{values:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/testdata/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// The messages' numbers, from their text ("message 77 xxx…").
    fn numbers(rows: &[DeletedRow]) -> Vec<i64> {
        let mut numbers: Vec<i64> = rows
            .iter()
            .map(|r| {
                r.values[2]
                    .as_text()
                    .unwrap()
                    .split(' ')
                    .nth(1)
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .collect();
        numbers.sort();
        numbers
    }

    #[test]
    fn rows_left_in_free_space() {
        let db = Database::open(fixture("sqlite-deleted.db")).unwrap();
        let rows = db.deleted_rows("message").unwrap();
        // Rows 206–236 were on the page that became the freelist's trunk: gone.
        let expected: Vec<i64> = [5, 77, 150]
            .into_iter()
            .chain(200..=205)
            .chain(237..=260)
            .collect();
        assert_eq!(numbers(&rows), expected);

        // Every column comes back, with the rowid where it survived.
        let row = rows
            .iter()
            .find(|r| r.values[1].as_text() == Some("GUID-0077"))
            .unwrap();
        assert_eq!(
            row.values[2].as_text(),
            Some(&*format!("message 77 {}", "x".repeat(77 % 40)))
        );
        assert_eq!(
            &row.values[3..],
            [
                Value::Int(3),
                Value::Int(700_000_000_000_000_077),
                Value::Int(1)
            ]
        );
        if let Some(id) = row.rowid {
            assert_eq!((id, &row.values[0]), (77, &Value::Int(77)));
        }
    }

    #[test]
    fn rows_deleted_in_the_log_survive_in_the_main_file() {
        let (main, wal) = (
            fixture("sqlite-deleted-wal.db"),
            fixture("sqlite-deleted-wal.db-wal"),
        );
        let db = Database::open_with_wal(main, Some(&wal)).unwrap();
        assert_eq!(db.table("message").unwrap().rows.len(), 48);
        let rows = db.deleted_rows("message").unwrap();
        assert_eq!(numbers(&rows), [10, 11]);
        assert_eq!(rows[0].rowid, Some(10));
    }

    #[test]
    fn nothing_deleted_means_nothing_found() {
        let db = Database::open(fixture("sqlite-test.db")).unwrap();
        assert_eq!(db.deleted_rows("items").unwrap(), []);
    }

    #[test]
    fn damaged_databases_never_panic() {
        let good = fixture("sqlite-deleted.db");
        let mut rng = crate::fuzz::Rng::new(0x5EED_0FDE_1E7E_D000);
        for _ in 0..crate::fuzz::rounds(200) {
            let mut bytes = good.clone();
            rng.damage(&mut bytes, good.len());
            if let Ok(db) = Database::open(bytes) {
                let _ = db.deleted_rows("message");
            }
        }
    }
}
