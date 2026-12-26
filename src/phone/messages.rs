//! Deleted text messages and iMessages, from the Messages database
//! (`Library/SMS/sms.db`) in an iPhone backup.
//!
//! Two kinds come back:
//! - messages in **Recently Deleted** (iOS 16 and later), which are still
//!   rows of the `message` table, listed in `chat_recoverable_message_join`;
//! - messages deleted for good, whose rows can still be read from the
//!   database's free space (see `sqlite::deleted`).
//!
//! Messages rewrites a row when its message is delivered, read or edited,
//! which leaves old copies of messages that still exist. Every message has a
//! unique `guid`, which tells those copies apart from deleted messages.
//!
//! The text is in the `text` column, or on newer iOS versions only inside
//! `attributedBody`, an archived NSAttributedString.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::io;

use crate::fs::Modified;
use crate::sqlite::{Database, Table, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub sent: Option<Modified>,
    pub from_me: bool,
    /// The other person's name, phone number or email, or the group's name,
    /// when known.
    pub contact: Option<String>,
    /// Who in a group sent it, when known.
    pub sender: Option<String>,
    pub text: String,
    /// Still in Recently Deleted, rather than read from free space.
    pub recently_deleted: bool,
}

/// Seconds from 1970 to 2001, where Apple's clock starts.
pub(super) const APPLE_EPOCH: i64 = 978_307_200;

/// Every deleted message that can still be read, oldest first.
pub fn deleted_messages(db: Vec<u8>, wal: Option<&[u8]>) -> io::Result<Vec<Message>> {
    let db = Database::open_with_wal(db, wal)?;
    let messages = db.table("message")?;
    let contacts = db
        .table("handle")
        .map(|handles| contacts(&handles))
        .unwrap_or_default();

    let column = |name: &str| messages.column(name);
    let columns = Columns {
        text: column("text"),
        body: column("attributedBody"),
        handle: column("handle_id"),
        date: column("date"),
        from_me: column("is_from_me"),
    };
    let read = |row: &[Value], recently_deleted: bool| -> Option<Message> {
        let get = |i: Option<usize>| i.and_then(|i| row.get(i));
        let text = get(columns.text)
            .and_then(Value::as_text)
            .map(str::to_string)
            .or_else(|| {
                get(columns.body)
                    .and_then(Value::as_blob)
                    .and_then(attributed_text)
            })?;
        // U+FFFC stands in for an attachment, which has its own file.
        let text = text.replace('\u{FFFC}', "").trim().to_string();
        if text.is_empty() {
            return None;
        }
        Some(Message {
            sent: get(columns.date)
                .and_then(Value::as_int)
                .and_then(apple_time),
            from_me: get(columns.from_me).and_then(Value::as_int) == Some(1),
            contact: get(columns.handle)
                .and_then(Value::as_int)
                .and_then(|h| contacts.get(&h).cloned()),
            sender: None,
            text,
            recently_deleted,
        })
    };

    let mut found = Vec::new();
    // Recently Deleted: still in the table, listed in the join table.
    if let (Ok(join), Some(rowid)) = (
        db.table("chat_recoverable_message_join"),
        messages.column("ROWID"),
    ) && let Some(message_id) = join.column("message_id")
    {
        let trashed: HashSet<i64> = join
            .rows
            .iter()
            .filter_map(|r| r[message_id].as_int())
            .collect();
        let in_trash = messages
            .rows
            .iter()
            .filter(|r| r[rowid].as_int().is_some_and(|id| trashed.contains(&id)));
        found.extend(in_trash.filter_map(|r| read(r, true)));
    }
    // Messages that still exist. One that was unsent keeps its row but loses
    // its text, so an old copy of it is a deleted message.
    let guid = messages.column("guid");
    let id = |row: &[Value]| Some(row.get(guid?)?.as_text()?.to_string());
    let mut known: HashSet<String> = messages
        .rows
        .iter()
        .filter(|row| read(row, false).is_some())
        .filter_map(|row| id(row))
        .collect();
    for row in db.deleted_rows("message")? {
        let Some(message) = read(&row.values, false) else {
            continue;
        };
        if id(&row.values).is_none_or(|id| known.insert(id)) {
            found.push(message);
        }
    }

    found.sort_by_key(|m| m.sent.map(|s| s.local()));
    Ok(found)
}

struct Columns {
    text: Option<usize>,
    body: Option<usize>,
    handle: Option<usize>,
    date: Option<usize>,
    from_me: Option<usize>,
}

/// handle ROWID → phone number or email.
fn contacts(handles: &Table) -> HashMap<i64, String> {
    let (Some(rowid), Some(id)) = (handles.column("ROWID"), handles.column("id")) else {
        return HashMap::new();
    };
    handles
        .rows
        .iter()
        .filter_map(|r| Some((r[rowid].as_int()?, r[id].as_text()?.to_string())))
        .collect()
}

/// Messages dates count from 2001: in seconds before iOS 11, in nanoseconds since.
fn apple_time(value: i64) -> Option<Modified> {
    if value <= 0 {
        return None;
    }
    let seconds = if value > 100_000_000_000 {
        value / 1_000_000_000
    } else {
        value
    };
    Some(Modified::Utc(seconds + APPLE_EPOCH))
}

/// The plain text inside an archived NSAttributedString ("typedstream").
/// The string follows its class name, `NSString`, as `+`, a length, then
/// UTF-8: lengths under 0x80 take one byte, 0x81 means a 16-bit length
/// follows, 0x82 a 32-bit one (both little-endian).
fn attributed_text(blob: &[u8]) -> Option<String> {
    let class = blob.windows(8).position(|w| w == b"NSString")? + 8;
    let plus = class
        + blob
            .get(class..class + 8)?
            .iter()
            .position(|&b| b == b'+')?
        + 1;
    let (len, at) = match *blob.get(plus)? {
        0x81 => (
            u16::from_le_bytes(blob.get(plus + 1..plus + 3)?.try_into().ok()?) as usize,
            plus + 3,
        ),
        0x82 => (
            u32::from_le_bytes(blob.get(plus + 1..plus + 5)?.try_into().ok()?) as usize,
            plus + 5,
        ),
        n if n < 0x80 => (n as usize, plus + 1),
        _ => return None,
    };
    let text = blob.get(at..at.checked_add(len)?)?;
    Some(String::from_utf8_lossy(text).into_owned())
}

/// A plain-text document listing messages from `app`, grouped by contact.
pub fn document(device: &str, app: &str, messages: &[Message]) -> String {
    let mut by_contact: Vec<(&str, Vec<&Message>)> = Vec::new();
    for m in messages {
        let contact = m.contact.as_deref().unwrap_or("Unknown contact");
        match by_contact.iter_mut().find(|(c, _)| *c == contact) {
            Some((_, list)) => list.push(m),
            None => by_contact.push((contact, vec![m])),
        }
    }

    let mut out = format!("Deleted messages from {device}\n\n");
    let _ = writeln!(
        out,
        "Recovered by Reclaimer from the {app} database in an iPhone backup."
    );
    if messages.iter().any(|message| message.recently_deleted) {
        out += "Messages marked (Recently Deleted) were still in that album. The others\n";
        out += "were read from the database's free space, and some may be cut short.\n";
    } else {
        out += "They were read from the database's free space, and some may be cut short.\n";
    }
    for (contact, list) in by_contact {
        let _ = write!(out, "\n── {contact} ──\n\n");
        for m in list {
            let when = m.sent.map(|s| {
                let t = s.local();
                format!(
                    "{}-{:02}-{:02} {:02}:{:02}",
                    t.year, t.month, t.day, t.hour, t.minute
                )
            });
            let who = if m.from_me {
                "Me"
            } else {
                m.sender.as_deref().unwrap_or(contact)
            };
            let trash = if m.recently_deleted {
                " (Recently Deleted)"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "{}  {who}{trash}",
                when.as_deref().unwrap_or("No date")
            );
            for line in m.text.lines() {
                let _ = writeln!(out, "    {line}");
            }
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_from_an_attributed_body() {
        let mut blob = b"\x04\x0bstreamtyped\x81\xe8\x03\x84\x01@\x84\x84\x84\x12NSAttributedString\x00\x84\x84\x08NSObject\x00\x85\x92\x84\x84\x84\x08NSString\x01\x94\x84\x01+".to_vec();
        blob.push(11);
        blob.extend_from_slice("Hello there".as_bytes());
        blob.extend_from_slice(b"\x86\x84\x02iI\x01\x0b\x92");
        assert_eq!(attributed_text(&blob).as_deref(), Some("Hello there"));

        // A long message: 0x81, then a 16-bit length.
        let long = "ü".repeat(200);
        let mut blob = b"NSString\x01\x94\x84\x01+\x81".to_vec();
        blob.extend_from_slice(&(long.len() as u16).to_le_bytes());
        blob.extend_from_slice(long.as_bytes());
        assert_eq!(attributed_text(&blob), Some(long));

        assert_eq!(attributed_text(b"NSString\x01+\x30short"), None);
    }

    #[test]
    fn damaged_databases_never_panic() {
        let good = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/iphone-backups/00008110-000A1B2C3D4E5F6A/",
            "3d/3d0d7e5fb2ce288813306e4d4636395e047a3d28"
        ))
        .unwrap();
        let mut rng = crate::fuzz::Rng::new(0x5135_5DB0_0000_0001);
        for _ in 0..crate::fuzz::rounds(200) {
            let mut bytes = good.clone();
            rng.damage(&mut bytes, good.len());
            let _ = deleted_messages(bytes, None);
        }
    }

    #[test]
    fn dates_in_seconds_and_nanoseconds() {
        // 1 Jan 2021 00:00 UTC, as iOS 10 and iOS 11+ store it.
        assert_eq!(apple_time(631_152_000), Some(Modified::Utc(1_609_459_200)));
        assert_eq!(
            apple_time(631_152_000_000_000_000),
            Some(Modified::Utc(1_609_459_200))
        );
        assert_eq!(apple_time(0), None);
    }
}
